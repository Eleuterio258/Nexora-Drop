import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';

import 'blake3.dart';
import 'discovery.dart';
import 'hex.dart';
import 'hub.dart';
import 'link.dart';
import 'protocol.dart';
import 'signaling.dart';
import 'store.dart';
import 'text.dart';

const _connectTimeout = Duration(seconds: 25);
const _decisionTimeout = Duration(minutes: 5);
const _maxPendingOffers = 3;
const _linkLost = 'A ligação caiu. Confirme que os dois dispositivos têm o Nexora Drop aberto e tente de novo.';

/// Algo que se pode enviar, lido aos poucos para caber na memória.
class Outbound {
  final FileMeta meta;
  final Stream<List<int>> Function() open;
  const Outbound(this.meta, this.open);
}

enum TransferState { connecting, waiting, active, done, rejected, cancelled, failed }

class TransferFile {
  final FileMeta meta;
  bool done = false;
  SavedFile? saved;
  TransferFile(this.meta);
}

class Transfer {
  final int key;
  final Peer peer;
  final bool sending;
  final List<TransferFile> files;
  final int total;
  int bytes = 0;
  double speed = 0;
  TransferState state;
  String? transport;
  List<String> words = const [];
  String? error;

  Transfer(this.key, this.peer, this.sending, this.files, this.state)
    : total = files.fold(0, (n, f) => n + f.meta.size);

  bool get running =>
      state == TransferState.connecting || state == TransferState.waiting || state == TransferState.active;
  double get fraction => total == 0 ? 1 : bytes / total;

  DateTime _markAt = DateTime.now();
  int _markBytes = 0;

  void _measure() {
    final now = DateTime.now();
    final ms = now.difference(_markAt).inMilliseconds;
    if (ms < 500) return;
    final rate = (bytes - _markBytes) * 1000 / ms;
    speed = speed == 0 ? rate : speed * 0.6 + rate * 0.4;
    _markAt = now;
    _markBytes = bytes;
  }

  void _start() {
    _markAt = DateTime.now();
    _markBytes = 0;
  }
}

class _Outgoing {
  final Transfer t;
  final List<Outbound> source;
  int id = 0;
  PeerLink? link;
  final decision = Completer<bool>();
  final allSaved = Completer<void>();
  _Outgoing(this.t, this.source);

  void settle() {
    if (!decision.isCompleted) decision.complete(false);
    if (!allSaved.isCompleted) allSaved.complete();
  }
}

class _Incoming {
  final Transfer t;
  final int id;
  final PeerLink link;
  PartFile? part;
  Blake3 hasher = Blake3();
  int current = -1;
  int got = 0;
  int unacked = 0;
  Future<void> chain = Future.value();
  _Incoming(this.t, this.id, this.link);
}

class _Corrupt implements Exception {}

class Profile {
  String name;
  bool visible;
  final String kind;
  final String os;
  Profile({required this.name, required this.visible, required this.kind, required this.os});
  Json toJson() => {'name': name, 'visible': visible, 'kind': kind, 'os': os};
}

class Notice {
  final String text;
  final bool error;
  const Notice(this.text, {this.error = false});
}

/// Uma ligação a um ponto de encontro: o desta app, o de outra app ou um servidor.
class _Conn {
  final int number;
  final Uri origin;
  late final Signaling signaling;
  String? instance;
  bool online = false;

  /// Ligação ao ponto de encontro da própria app.
  final bool own;

  /// Servidor escolhido pela pessoa, para a Internet: nunca desiste de lhe ligar.
  bool permanent;
  String selfId = '';
  List<dynamic> iceServers = const [];
  int relayMaxBytes = 0;
  List<Peer> peers = const [];
  _Conn(this.number, this.origin, {this.own = false, this.permanent = false, this.instance});
}

/// Estado e regras das transferências. Não depende de nenhum ecrã.
///
/// Cada app é também um ponto de encontro ([Hub]). As apps que se descobrem na rede ligam-se entre
/// si, e os dispositivos de todas as ligações aparecem numa só lista.
class DropClient extends ChangeNotifier {
  final Profile profile;
  final FileStore store;
  final DirectFactory? directFactory;
  final void Function(bool busy)? onBusy;

  /// Número aleatório desta execução, igual em todas as ligações.
  final String instance = randomHex(16);

  /// Servidor para a Internet, se a pessoa escolheu algum.
  Uri? server;

  /// Chamado quando se confirma que o servidor escolhido é mesmo um servidor, e não outra app.
  void Function(Uri? server)? onServerChanged;

  /// Endereço desta app na rede local, quando existe.
  Uri? address;
  List<Peer> peers = const [];
  final List<Transfer> transfers = [];
  String? code;

  final _notices = StreamController<Notice>.broadcast();
  Stream<Notice> get notices => _notices.stream;

  Hub? _hub;
  Discovery? _discovery;
  final Map<int, _Conn> _conns = {};
  int _nextConn = 1;

  /// Respostas em falta a um código escrito à mão, enviado a todas as ligações.
  int _codeReplies = 0;
  final Map<String, PeerLink> _links = {};
  final Map<String, List<Completer<PeerLink>>> _waiters = {};
  final Map<int, _Outgoing> _outgoing = {};
  final Map<int, _Incoming> _incoming = {};
  int _nextKey = 1;
  bool _wantCode = false;
  Timer? _codeTimer;
  Timer? _progressTimer;
  bool _busy = false;
  bool _disposed = false;

  DropClient({required this.profile, required this.store, this.directFactory, this.onBusy});

  // ---- servidor e perfil ----

  /// Põe a app disponível para os outros dispositivos da rede.
  Future<void> open(PageLoader page, {int port = defaultPort, bool discover = true}) async {
    try {
      final hub = await Hub.start(instance: instance, page: page, port: port);
      if (_disposed) return unawaited(hub.close());
      _hub = hub;
      _dial(Uri(scheme: 'http', host: '127.0.0.1', port: hub.port), own: true);
      if (discover) _discovery = Discovery(instance: instance, port: hub.port, onFound: _onFound);
      await refreshAddress();
    } catch (_) {
      _notify('Não foi possível abrir a ligação aos outros dispositivos. Feche a app e abra-a de novo.', error: true);
    }
  }

  Future<void> refreshAddress() async {
    final list = await localAddresses();
    final port = _hub?.port;
    address = list.isEmpty || port == null ? null : Uri(scheme: 'http', host: list.first.address, port: port);
    _changed();
  }

  @visibleForTesting
  int? get port => _hub?.port;

  bool get serverOnline => _conns.values.any((c) => c.permanent && c.online);

  void _onFound(String other, Uri origin) {
    // Só um dos dois liga, para não haver duas ligações entre o mesmo par.
    final known = _conns.values.any((c) => c.instance == other || c.origin == origin);
    if (instance.compareTo(other) < 0 && !known) _dial(origin, other: other);
  }

  _Conn _dial(Uri origin, {bool own = false, bool permanent = false, String? other, void Function()? onGiveUp}) {
    final c = _Conn(_nextConn++, origin, own: own, permanent: permanent, instance: other);
    _conns[c.number] = c;
    c.signaling = Signaling(
      origin: origin,
      profile: () => {...profile.toJson(), 'instance': instance},
      onMessage: (m) => _onServer(c, m),
      onRelay: (from, data) => _links['${c.number}:$from']?.receiveRelay(data),
      onStatus: (value) => _onStatus(c, value),
      maxAttempts: own || permanent ? null : 3,
      onGiveUp: () {
        _closeConn(c);
        onGiveUp?.call();
      },
    );
    return c;
  }

  void _closeConn(_Conn c) {
    if (!_conns.containsKey(c.number)) return;
    for (final peer in c.peers) {
      _dropLink('${c.number}:${peer.id}', _linkLost);
    }
    c.signaling.close();
    _conns.remove(c.number);
    _publish();
  }

  /// Escolhe o servidor para a Internet; null deixa de usar um.
  void useServer(Uri? origin) {
    for (final c in [..._conns.values]) {
      if (c.permanent && c.origin != origin) _closeConn(c);
    }
    server = origin;
    if (origin != null && !_conns.values.any((c) => c.origin == origin)) _dial(origin, permanent: true);
    _changed();
  }

  /// Liga ao endereço de um QR Code ou escrito à mão, e usa o código que o acompanha.
  void connectTo(Uri origin, {String? code}) {
    final c =
        _conns.values.where((c) => c.origin == origin).firstOrNull ??
        _dial(
          origin,
          onGiveUp: () => _notify(
            'Não foi possível ligar a ${origin.authority}. Confirme que os dois dispositivos estão na mesma rede e com o Nexora Drop aberto.',
            error: true,
          ),
        );
    if (code != null) {
      _codeReplies = 1;
      c.signaling.send({'t': 'code-join', 'code': code});
    }
  }

  void wake() {
    for (final c in _conns.values) {
      c.signaling.wake();
    }
    unawaited(_discovery?.announce());
    unawaited(refreshAddress());
  }

  void updateProfile({String? name, bool? visible}) {
    profile
      ..name = name ?? profile.name
      ..visible = visible ?? profile.visible;
    for (final c in _conns.values) {
      c.signaling.send({'t': 'update', 'name': profile.name, 'visible': profile.visible});
    }
    _changed();
  }

  /// O código e o QR Code vêm do servidor da Internet, se estiver ligado, porque servem em qualquer rede.
  _Conn? get _codeConn =>
      _conns.values.where((c) => c.permanent && c.online).firstOrNull ??
      _conns.values.where((c) => c.own && c.online).firstOrNull;

  /// Endereço a mostrar com o código.
  Uri? get codeOrigin {
    final c = _codeConn;
    return c == null || c.own ? address : c.origin;
  }

  void showCode() {
    _wantCode = true;
    if (code == null) _codeConn?.signaling.send({'t': 'code-create'});
  }

  void hideCode() {
    _wantCode = false;
    _codeTimer?.cancel();
    code = null;
  }

  /// Um código escrito sem endereço pode ser de qualquer uma das ligações.
  void joinCode(String digits) {
    final online = _conns.values.where((c) => c.online).toList();
    _codeReplies = online.length;
    for (final c in online) {
      c.signaling.send({'t': 'code-join', 'code': digits});
    }
  }

  void _notify(String text, {bool error = false}) {
    if (!_disposed) _notices.add(Notice(text, error: error));
  }

  void _changed() {
    if (_disposed) return;
    final busy = transfers.any((t) => t.state == TransferState.active);
    if (busy != _busy) {
      _busy = busy;
      onBusy?.call(busy);
    }
    notifyListeners();
  }

  void _progress(Transfer t) {
    t._measure();
    _progressTimer ??= Timer(const Duration(milliseconds: 100), () {
      _progressTimer = null;
      _changed();
    });
  }

  void _setState(Transfer t, TransferState state, [String? error]) {
    if (!t.running) return;
    t
      ..state = state
      ..error = error;
    _changed();
  }

  void _onStatus(_Conn c, bool value) {
    c.online = value;
    if (!value) {
      for (final MapEntry(:key, value: link) in [..._links.entries]) {
        if (key.startsWith('${c.number}:') && link.transport != 'direct') _dropLink(key, _linkLost, tellPeer: false);
      }
      c.peers = const [];
      _publish();
    }
    if (c.own || c.permanent) {
      // A origem do código pode ter mudado.
      _codeTimer?.cancel();
      code = null;
      if (_wantCode) showCode();
    }
    _changed();
  }

  /// Junta os dispositivos de todas as ligações, cada app uma só vez.
  void _publish() {
    final seen = {instance};
    // Primeiro quem está no ponto de encontro desta app, depois o dono de cada um dos outros.
    int rank(_Conn c, Peer p) => c.own ? 0 : (p.instance != null && p.instance == c.instance ? 1 : 2);
    final all = [
      for (final c in _conns.values)
        for (final p in c.peers) (rank(c, p), p.withId('${c.number}:${p.id}')),
    ]..sort((a, b) => a.$1 - b.$1);
    peers = [
      for (final (_, p) in all)
        if (p.instance == null || seen.add(p.instance!)) p,
    ]..sort((a, b) => a.name == b.name ? a.id.compareTo(b.id) : a.name.compareTo(b.name));
    _changed();
  }

  Peer? _peer(String id) {
    final (c, raw) = _route(id);
    return c?.peers.where((p) => p.id == raw).firstOrNull?.withId(id);
  }

  (_Conn?, String) _route(String peerId) {
    final colon = peerId.indexOf(':');
    return (_conns[int.parse(peerId.substring(0, colon))], peerId.substring(colon + 1));
  }

  /// Duas apps que se ligaram uma à outra ficam só com a ligação pedida pela de menor número.
  void _dropDuplicates() {
    final seen = {
      for (final c in _conns.values)
        if (c.own)
          for (final p in c.peers)
            if (p.instance != null && instance.compareTo(p.instance!) > 0) p.instance!,
    };
    for (final c in [..._conns.values]) {
      if (!c.own && c.selfId.isNotEmpty && c.instance != null && !seen.add(c.instance!)) _closeConn(c);
    }
  }

  void _onServer(_Conn c, Json m) {
    switch (m['t']) {
      case 'welcome':
        c
          ..selfId = m['id'] as String
          ..instance = m['instance'] is String ? m['instance'] as String : null
          ..iceServers = m['iceServers'] is List ? m['iceServers'] as List : const []
          ..relayMaxBytes = m['relayMaxBytes'] is int ? m['relayMaxBytes'] as int : 0;
        if (c.own) return;
        if (c.instance == instance) {
          _closeConn(c);
          return _notify('Esse é o endereço deste dispositivo.', error: true);
        }
        _classify(c);
        _dropDuplicates();
      case 'peers':
        final list = m['peers'];
        final next = [if (list is List) ...list.map(Peer.parse).nonNulls];
        final epochs = {for (final p in next) p.id: p.epoch};
        for (final old in c.peers) {
          final key = '${c.number}:${old.id}';
          // Pelo servidor intermédio, sair ou voltar a ligar-se perde blocos: a ligação acabou.
          if (_links[key]?.transport == 'relay' && epochs[old.id] != old.epoch) _dropLink(key, _linkLost);
        }
        c.peers = next;
        _dropDuplicates();
        _publish();
      case 'code':
        if (!_wantCode || c != _codeConn) return;
        code = m['code'] as String;
        final ttl = m['ttlMs'] is int ? m['ttlMs'] as int : 300000;
        _codeTimer?.cancel();
        _codeTimer = Timer(Duration(milliseconds: max(5000, ttl - 10000)), () => c.signaling.send({'t': 'code-create'}));
        _changed();
      case 'paired':
        _codeReplies = 0;
        _notify('Ligado a ${Peer.parse(m['peer'])?.name ?? 'outro dispositivo'}');
        if (_wantCode && c == _codeConn) c.signaling.send({'t': 'code-create'});
      case 'signal':
        if (m['from'] is String && m['data'] is Json) _onSignal('${c.number}:${m['from']}', m['data'] as Json);
      case 'error':
        final peer = m['peer'];
        _onServerError('${m['error']}', peer is String ? '${c.number}:$peer' : null);
    }
  }

  /// Uma app encontra-se sozinha da próxima vez. Só um servidor a sério vale a pena guardar.
  void _classify(_Conn c) {
    if (c.instance == null && !c.permanent) {
      c.permanent = true;
      for (final old in [..._conns.values]) {
        if (old.permanent && old != c) _closeConn(old);
      }
      server = c.origin;
      onServerChanged?.call(server);
    } else if (c.instance != null && c.permanent) {
      c.permanent = false;
      server = null;
      onServerChanged?.call(null);
    }
  }

  void _onServerError(String error, String? peer) {
    if (error.startsWith('code-') || error == 'rate-limited') {
      // Só é um erro se nenhuma das ligações reconhecer o código.
      if (_codeReplies == 0 || --_codeReplies > 0) return;
    }
    switch (error) {
      case 'code-invalid':
        _notify('Esse código não existe ou já expirou. Peça um novo no outro dispositivo.', error: true);
      case 'code-own':
        _notify('Esse é o código deste dispositivo. Escreva-o no outro.', error: true);
      case 'rate-limited':
        _notify('Demasiadas tentativas. Espere um minuto e tente de novo.', error: true);
      case 'relay-limit' when peer != null:
        _dropLink(peer, 'O limite de dados do servidor foi atingido.');
      case 'peer-unavailable' when peer != null:
        if (_links[peer]?.state == LinkState.connecting) _dropLink(peer, _linkLost, tellPeer: false);
        _failWaiters(peer);
    }
  }

  // ---- ligações ----

  static final _sidFormat = RegExp(r'^[0-9a-f]{32}$');

  @visibleForTesting
  bool initiatesLinkTo(Peer peer) => _initiates(peer.id);

  bool _initiates(String peerId) {
    final (c, id) = _route(peerId);
    return c != null && c.selfId.compareTo(id) < 0;
  }

  void _onSignal(String from, Json s) {
    final link = _links[from];
    final sid = s['sid'];
    switch (s['k']) {
      case 'knock':
        if (_initiates(from) && link?.state != LinkState.connecting) _createLink(from, randomHex(16));
      case 'start':
        final commit = s['commit'];
        if (!_initiates(from) && sid is String && _sidFormat.hasMatch(sid) && commit is String) {
          _createLink(from, sid, commit);
        }
      default:
        if (link != null && link.sid == sid) link.handle(s);
    }
  }

  void _createLink(String peerId, String sid, [String? commit]) {
    _dropLink(peerId, _linkLost, tellPeer: false, keepWaiters: true);
    final (c, id) = _route(peerId);
    if (c == null) return;
    _links[peerId] = PeerLink(
      sid: sid,
      peerCommit: commit,
      iceServers: c.iceServers,
      relayAllowed: c.relayMaxBytes > 0,
      directFactory: directFactory,
      signal: (data) => c.signaling.send({'t': 'signal', 'to': id, 'data': data}),
      relay: (data) => c.signaling.relay(id, data),
      onReady: (link) {
        for (final w in _waiters.remove(peerId) ?? const <Completer<PeerLink>>[]) {
          w.complete(link);
        }
      },
      onFrame: (link, frame) => _onFrame(peerId, link, frame),
      onClose: (link) {
        if (_links[peerId] != link) return;
        _links.remove(peerId);
        _failWaiters(peerId);
        _failTransfers(link, _linkLost);
      },
    );
  }

  void _dropLink(String peerId, String reason, {bool tellPeer = true, bool keepWaiters = false}) {
    final link = _links.remove(peerId);
    if (link == null) return;
    link.close(tellPeer: tellPeer);
    if (!keepWaiters) _failWaiters(peerId);
    _failTransfers(link, reason);
  }

  void _failTransfers(PeerLink link, String reason) {
    for (final o in [..._outgoing.values]) {
      if (o.link != link) continue;
      _setState(o.t, TransferState.failed, reason);
      o.settle();
    }
    for (final x in [..._incoming.values]) {
      if (x.link == link) _endIncoming(x, TransferState.failed, reason);
    }
  }

  void _failWaiters(String peerId) {
    for (final w in _waiters.remove(peerId) ?? const <Completer<PeerLink>>[]) {
      w.completeError('Não foi possível ligar. Confirme que o Nexora Drop está aberto no outro dispositivo.');
    }
  }

  Future<PeerLink> _connect(String peerId) {
    final existing = _links[peerId];
    if (existing?.state == LinkState.ready) return Future.value(existing);
    final waiter = Completer<PeerLink>();
    final list = _waiters.putIfAbsent(peerId, () => [])..add(waiter);
    Timer(_connectTimeout, () {
      if (_waiters[peerId] == list) _failWaiters(peerId);
    });
    if (existing == null) {
      // Só o identificador menor inicia, para os dois nunca se cruzarem.
      if (_initiates(peerId)) {
        _createLink(peerId, randomHex(16));
      } else {
        final (c, id) = _route(peerId);
        c?.signaling.send({
          't': 'signal',
          'to': id,
          'data': {'k': 'knock'},
        });
      }
    }
    return waiter.future;
  }

  // ---- envio ----

  void send(Peer peer, List<Outbound> source) {
    if (source.isEmpty) return;
    if (source.length > maxFiles) return _notify('Envie no máximo $maxFiles ficheiros de cada vez.', error: true);
    final t = Transfer(_nextKey++, peer, true, [for (final s in source) TransferFile(s.meta)], TransferState.connecting);
    final o = _Outgoing(t, source);
    _outgoing[t.key] = o;
    transfers.insert(0, t);
    _changed();
    unawaited(_runSend(o).catchError((Object e) => _setState(t, TransferState.failed, e is String ? e : _linkLost)));
  }

  /// Volta a enviar só os ficheiros que o outro lado ainda não guardou.
  void retry(Transfer t) {
    final o = _outgoing[t.key];
    if (o == null) return;
    // A mesma app pode ter voltado por outra ligação.
    final peer =
        _peer(t.peer.id) ??
        peers.where((p) => p.instance != null && p.instance == t.peer.instance).firstOrNull;
    if (peer == null) return _notify('${t.peer.name} já não está disponível. Volte a ligá-lo.', error: true);
    final missing = [
      for (var i = 0; i < o.source.length; i++)
        if (!t.files[i].done) o.source[i],
    ];
    dismiss(t);
    send(peer, missing);
  }

  Future<void> _runSend(_Outgoing o) async {
    final t = o.t;
    final link = await _connect(t.peer.id);
    if (!t.running) return;
    if (link.transport == 'relay' && t.total * 1.01 > (_route(t.peer.id).$1?.relayMaxBytes ?? 0)) {
      throw 'Não foi possível ligar directamente, e o envio excede o limite do servidor. '
          'Ponha os dois dispositivos na mesma rede Wi-Fi.';
    }
    o
      ..link = link
      ..id = link.nextId++;
    t
      ..transport = link.transport
      ..words = link.words;
    _setState(t, TransferState.waiting);
    link.sendControl({
      't': 'offer',
      'id': o.id,
      'files': [for (final f in t.files) f.meta.toJson()],
    });
    final timeout = Timer(_decisionTimeout, () {
      link.sendControl({'t': 'cancel', 'id': o.id, 'by': 'sender', 'reason': 'user'});
      _setState(t, TransferState.failed, '${t.peer.name} não respondeu.');
      o.settle();
    });
    final accepted = await o.decision.future;
    timeout.cancel();
    if (!accepted || !t.running) return;

    t._start();
    _setState(t, TransferState.active);
    for (var i = 0; i < o.source.length; i++) {
      if (!t.running) return;
      final file = o.source[i];
      link.sendControl({'t': 'file', 'id': o.id, 'i': i});
      final hasher = Blake3();
      var sent = 0;
      Never unreadable() {
        link.sendControl({'t': 'cancel', 'id': o.id, 'by': 'sender', 'reason': 'read'});
        throw 'Não foi possível ler "${baseName(file.meta.path)}". Foi movido ou alterado?';
      }

      final reader = StreamIterator(file.open());
      try {
        while (true) {
          final bool more;
          try {
            more = await reader.moveNext();
          } catch (_) {
            unreadable();
          }
          if (!more) break;
          final block = reader.current is Uint8List ? reader.current as Uint8List : Uint8List.fromList(reader.current);
          for (var at = 0; at < block.length; at += chunkBytes) {
            final part = Uint8List.sublistView(block, at, min(at + chunkBytes, block.length));
            sent += part.length;
            if (sent > file.meta.size) unreadable();
            hasher.add(part);
            if (!await link.sendChunk(o.id, part)) throw _linkLost;
            if (!t.running) return;
          }
        }
      } finally {
        await reader.cancel();
      }
      if (sent != file.meta.size) unreadable();
      link.sendControl({'t': 'file-end', 'id': o.id, 'i': i, 'hash': hasher.digest()});
    }
    await o.allSaved.future;
    _setState(t, TransferState.done);
  }

  // ---- recepção ----

  Transfer? get request =>
      transfers.where((t) => !t.sending && t.state == TransferState.waiting).lastOrNull;

  void accept(Transfer t) {
    final x = _incoming[t.key];
    if (x == null || t.state != TransferState.waiting) return;
    t._start();
    _setState(t, TransferState.active);
    x.link.sendControl({'t': 'accept', 'id': x.id});
  }

  void reject(Transfer t) {
    final x = _incoming[t.key];
    if (x == null || t.state != TransferState.waiting) return;
    x.link.sendControl({'t': 'reject', 'id': x.id});
    dismiss(t);
  }

  void cancel(Transfer t) {
    final o = _outgoing[t.key];
    if (o != null) {
      if (o.id != 0) o.link?.sendControl({'t': 'cancel', 'id': o.id, 'by': 'sender', 'reason': 'user'});
      _setState(t, TransferState.cancelled);
      o.settle();
    }
    final x = _incoming[t.key];
    if (x != null) {
      x.link.sendControl({'t': 'cancel', 'id': x.id, 'by': 'receiver', 'reason': 'user'});
      _endIncoming(x, TransferState.cancelled);
    }
  }

  void dismiss(Transfer t) {
    _incoming.remove(t.key);
    _outgoing.remove(t.key);
    transfers.remove(t);
    _changed();
  }

  _Incoming? _findIncoming(PeerLink link, Object? id) =>
      _incoming.values.where((x) => x.link == link && x.id == id).firstOrNull;
  _Outgoing? _findOutgoing(PeerLink link, Object? id) =>
      _outgoing.values.where((o) => o.link == link && o.id == id).firstOrNull;

  void _onFrame(String peerId, PeerLink link, Frame frame) {
    if (frame is ChunkFrame) {
      final x = _findIncoming(link, frame.id);
      // Uma transferência cancelada ainda recebe blocos a caminho: confirmá-los liberta a janela do outro lado.
      void discard() => link.sendControl({'t': 'ack', 'id': frame.id, 'n': frame.data.length});
      if (x == null || x.t.state != TransferState.active) return discard();
      return _enqueue(x, () => _writeChunk(x, frame.data), discard);
    }
    final m = (frame as ControlFrame).message;
    final id = m['id'];
    switch (m['t']) {
      case 'offer':
        _onOffer(peerId, link, m);
      case 'accept':
        final o = _findOutgoing(link, id);
        if (o != null && !o.decision.isCompleted) o.decision.complete(true);
      case 'reject':
        final o = _findOutgoing(link, id);
        if (o == null || o.t.state != TransferState.waiting) return;
        _setState(o.t, TransferState.rejected);
        o.settle();
      case 'ack':
        link.acked(m['n']);
        final o = _findOutgoing(link, id);
        final n = m['n'];
        if (o == null || o.t.state != TransferState.active || n is! int || n < 0) return;
        o.t.bytes = min(o.t.total, o.t.bytes + n);
        _progress(o.t);
      case 'saved':
        final o = _findOutgoing(link, id);
        final i = m['i'];
        if (o == null || i is! int || i < 0 || i >= o.t.files.length) return;
        o.t.files[i].done = true;
        if (o.t.files.every((f) => f.done) && !o.allSaved.isCompleted) o.allSaved.complete();
      case 'file':
        final x = _findIncoming(link, id);
        if (x?.t.state == TransferState.active) _enqueue(x!, () => _beginFile(x, m['i']));
      case 'file-end':
        final x = _findIncoming(link, id);
        if (x?.t.state == TransferState.active) _enqueue(x!, () => _endFile(x, m['i'], m['hash']));
      case 'cancel':
        _onCancel(link, m);
    }
  }

  void _onCancel(PeerLink link, Json m) {
    final reason = m['reason'];
    if (m['by'] == 'sender') {
      final x = _findIncoming(link, m['id']);
      if (x == null) return;
      if (x.t.state == TransferState.waiting) _notify('${x.t.peer.name} cancelou o envio.');
      return reason == 'read'
          ? _endIncoming(x, TransferState.failed, 'Um ficheiro deixou de estar disponível no outro dispositivo.')
          : _endIncoming(x, TransferState.cancelled);
    }
    final o = _findOutgoing(link, m['id']);
    if (o == null) return;
    switch (reason) {
      case 'write':
        _setState(o.t, TransferState.failed, 'O outro dispositivo não conseguiu guardar os ficheiros. Pode não ter espaço.');
      case 'corrupt':
        _setState(o.t, TransferState.failed, 'Um ficheiro chegou alterado e foi descartado.');
      default:
        _setState(o.t, TransferState.cancelled);
    }
    o.settle();
  }

  void _onOffer(String peerId, PeerLink link, Json m) {
    final id = m['id'];
    final files = validateOffer(m['files']);
    final peer = _peer(peerId);
    final pending = _incoming.values.where((x) => x.link == link && x.t.state == TransferState.waiting).length;
    if (files == null || peer == null || id is! int || pending >= _maxPendingOffers || _findIncoming(link, id) != null) {
      return link.sendControl({'t': 'reject', 'id': id});
    }
    final t = Transfer(_nextKey++, peer, false, [for (final f in files) TransferFile(f)], TransferState.waiting)
      ..transport = link.transport
      ..words = link.words;
    _incoming[t.key] = _Incoming(t, id, link);
    transfers.insert(0, t);
    _changed();
  }

  /// As escritas são assíncronas, mas têm de acontecer pela ordem de chegada.
  void _enqueue(_Incoming x, Future<void> Function() work, [void Function()? discard]) {
    x.chain = x.chain.then((_) async {
      if (x.t.state != TransferState.active) return discard?.call();
      try {
        await work();
      } catch (e) {
        final corrupt = e is _Corrupt;
        x.link.sendControl({'t': 'cancel', 'id': x.id, 'by': 'receiver', 'reason': corrupt ? 'corrupt' : 'write'});
        _endIncoming(
          x,
          TransferState.failed,
          corrupt ? 'Um ficheiro chegou alterado e foi descartado.' : 'Não foi possível guardar. Confirme se há espaço livre.',
        );
      }
    });
  }

  Future<void> _beginFile(_Incoming x, Object? i) async {
    if (i is! int || i != x.t.files.indexWhere((f) => !f.done) || x.current != -1) throw _Corrupt();
    x
      ..hasher = Blake3()
      ..current = i
      ..got = 0
      ..part = await PartFile.create(await store.temporary(), 'nexora-${randomHex(8)}.part');
  }

  Future<void> _writeChunk(_Incoming x, Uint8List data) async {
    if (x.current < 0 || x.got + data.length > x.t.files[x.current].meta.size) throw _Corrupt();
    x.hasher.add(data);
    await x.part!.write(data);
    x
      ..got += data.length
      ..unacked += data.length;
    x.t.bytes += data.length;
    if (x.unacked >= ackBytes) _flushAck(x);
    _progress(x.t);
  }

  void _flushAck(_Incoming x) {
    if (x.unacked > 0) x.link.sendControl({'t': 'ack', 'id': x.id, 'n': x.unacked});
    x.unacked = 0;
  }

  Future<void> _endFile(_Incoming x, Object? i, Object? hash) async {
    if (x.current < 0 || i != x.current) throw _Corrupt();
    final file = x.t.files[x.current];
    if (x.got != file.meta.size || x.hasher.digest() != hash) throw _Corrupt();
    _flushAck(x);
    final part = x.part!;
    await part.finish();
    if (!x.t.running) return;
    file.saved = await store.save(part.file, file.meta.path, file.meta.type);
    x
      ..part = null
      ..current = -1;
    file.done = true;
    x.link.sendControl({'t': 'saved', 'id': x.id, 'i': i});
    if (x.t.files.every((f) => f.done)) _setState(x.t, TransferState.done);
  }

  void _endIncoming(_Incoming x, TransferState state, [String? error]) {
    if (!x.t.running) return;
    // Um pedido que nunca foi aceite não deixa rasto na lista.
    if (x.t.state == TransferState.waiting) return dismiss(x.t);
    _setState(x.t, state, error);
    _flushAck(x);
    x.chain = x.chain.then((_) async {
      await x.part?.discard();
      x.part = null;
    }).catchError((Object _) {});
  }

  @override
  void dispose() {
    _disposed = true;
    for (final link in [..._links.values]) {
      link.close();
    }
    _discovery?.close();
    for (final c in _conns.values) {
      c.signaling.close();
    }
    unawaited(_hub?.close());
    _codeTimer?.cancel();
    _progressTimer?.cancel();
    unawaited(_notices.close());
    super.dispose();
  }
}
