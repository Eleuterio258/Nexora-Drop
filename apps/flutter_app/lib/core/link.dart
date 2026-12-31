import 'dart:async';
import 'dart:typed_data';

import 'protocol.dart';
import 'secure.dart';

const _directTimeout = Duration(seconds: 8);

/// Canal directo entre dispositivos (WebRTC). A implementação fica em `platform/rtc.dart`.
abstract class DirectChannel {
  /// Chamado com cada candidato ICE local.
  void Function(Json candidate)? onCandidate;
  void Function()? onOpen;
  void Function(Uint8List data)? onData;
  void Function()? onClosed;

  Future<Json> createOffer();
  Future<Json> acceptOffer(Json description);
  Future<void> acceptAnswer(Json description);
  Future<void> addCandidate(Json candidate);
  Future<void> send(Uint8List data);
  Future<void> close();
}

typedef DirectFactory = DirectChannel Function(List<dynamic> iceServers);

enum LinkState { connecting, ready, closed }

/// Ligação segura a um dispositivo, com a mesma sequência de `apps/web/src/lib/link.ts`:
/// start → key → reveal, depois WebRTC, e servidor intermédio se o canal directo não abrir a tempo.
class PeerLink {
  final String sid;
  final String? _peerCommit;
  final List<dynamic> iceServers;
  final bool relayAllowed;
  final DirectFactory? directFactory;
  final void Function(Json) signal;
  final bool Function(Uint8List) relay;
  final void Function(PeerLink) onReady;
  final void Function(PeerLink, Frame) onFrame;
  final void Function(PeerLink) onClose;

  LinkState state = LinkState.connecting;

  /// 'direct', 'relay' ou null enquanto liga.
  String? transport;
  List<String> words = const [];
  int nextId = 1;

  final Future<OwnKeys> _keys = OwnKeys.create();
  SecureChannel? _secure;
  final _decoder = FrameDecoder();
  DirectChannel? _direct;
  /// Candidatos locais à espera de a descrição seguir; null depois disso. O WebRTC nativo pode
  /// anunciá-los antes de devolver a descrição, e o outro lado ignora os que chegam primeiro.
  List<Json>? _early = [];
  Timer? _timer;
  Future<void> _signals = Future.value();
  Future<void> _outbox = Future.value();
  int _inFlight = 0;
  final List<Completer<void>> _waiting = [];

  PeerLink({
    required this.sid,
    this._peerCommit,
    required this.iceServers,
    required this.relayAllowed,
    required this.directFactory,
    required this.signal,
    required this.relay,
    required this.onReady,
    required this.onFrame,
    required this.onClose,
  }) {
    _signals = _keys.then((keys) {
      signal(_initiator
          ? {'k': 'start', 'sid': sid, 'commit': commitment(keys.publicHex)}
          : {'k': 'key', 'sid': sid, 'pub': keys.publicHex});
    });
  }

  bool get _initiator => _peerCommit == null;

  void handle(Json s) {
    _signals = _signals.then((_) async {
      if (state != LinkState.closed) await _process(s);
    }).catchError((Object _) => close());
  }

  Future<void> _process(Json s) async {
    switch (s['k']) {
      case 'key':
        if (!_initiator || _secure != null) return;
        await _agree(s['pub'] as String);
        signal({'k': 'reveal', 'sid': sid, 'pub': (await _keys).publicHex});
        if (directFactory == null) return _fallback();
        await _offer();
      case 'reveal':
        if (_initiator || _secure != null) return;
        final pub = s['pub'] as String;
        if (commitment(pub) != _peerCommit) throw const FormatException('a chave não corresponde ao compromisso');
        await _agree(pub);
      case 'sdp':
        if (_secure == null || transport == 'relay') return;
        final description = s['desc'] as Json;
        if (description['type'] == 'offer') {
          if (_initiator || directFactory == null) return;
          final answer = await _connection().acceptOffer(description);
          _describe(answer);
        } else {
          await _direct?.acceptAnswer(description);
        }
      case 'ice':
        try {
          await _direct?.addCandidate(s['cand'] as Json);
        } catch (_) {
          // Um candidato inválido não impede os outros.
        }
      case 'relay':
        if (!_initiator && _secure != null && relayAllowed) _useRelay();
      case 'bye':
        close(tellPeer: false);
    }
  }

  Future<void> _agree(String pub) async {
    final keys = await deriveKeys(await _keys, pub, initiator: _initiator, sid: sid);
    _secure = SecureChannel(keys);
    words = keys.words;
  }

  DirectChannel _connection() {
    final direct = directFactory!(iceServers);
    _direct = direct;
    direct.onCandidate = (c) {
      final early = _early;
      early != null ? early.add(c) : signal({'k': 'ice', 'sid': sid, 'cand': c});
    };
    direct.onOpen = () {
      if (_direct == direct && state == LinkState.connecting) _ready('direct');
    };
    direct.onData = (data) {
      if (_direct != direct) return;
      // Os primeiros dados podem chegar antes do aviso de abertura.
      if (state == LinkState.connecting) _ready('direct');
      _receive(data);
    };
    direct.onClosed = () {
      if (_direct != direct) return;
      if (state == LinkState.connecting) {
        if (_initiator) _fallback();
      } else {
        close();
      }
    };
    return direct;
  }

  Future<void> _offer() async {
    final direct = _connection();
    _timer = Timer(_directTimeout, _fallback);
    try {
      final description = await direct.createOffer();
      if (_direct == direct) _describe(description);
    } catch (_) {
      _fallback();
    }
  }

  void _describe(Json description) {
    signal({'k': 'sdp', 'sid': sid, 'desc': description});
    for (final c in _early ?? const <Json>[]) {
      signal({'k': 'ice', 'sid': sid, 'cand': c});
    }
    _early = null;
  }

  void _fallback() {
    if (state != LinkState.connecting) return;
    if (!relayAllowed) return close();
    signal({'k': 'relay', 'sid': sid});
    _useRelay();
  }

  void _useRelay() {
    final direct = _direct;
    _direct = null;
    unawaited(direct?.close());
    _ready('relay');
  }

  void _ready(String via) {
    _timer?.cancel();
    transport = via;
    state = LinkState.ready;
    onReady(this);
  }

  /// Passa pela fila dos sinais: os primeiros blocos podem chegar antes de as chaves estarem prontas.
  void receiveRelay(Uint8List data) {
    _signals = _signals.then((_) {
      if (transport == 'relay') _receive(data);
    }).catchError((Object _) => close());
  }

  void _receive(Uint8List data) {
    final secure = _secure;
    if (state == LinkState.closed || secure == null) return;
    final Frame? frame;
    try {
      frame = _decoder.push(secure.open(data));
    } catch (_) {
      return close();
    }
    if (frame != null) onFrame(this, frame);
  }

  /// A fila garante que os blocos saem pela ordem do contador de cifra.
  Future<void> _transmit(Uint8List plain) {
    return _outbox = _outbox.then((_) async {
      if (state != LinkState.ready) return;
      final sealed = _secure!.seal(plain);
      if (transport == 'relay') {
        if (!relay(sealed)) close();
      } else {
        await _direct?.send(sealed);
      }
    }).catchError((Object _) => close());
  }

  void sendControl(Json message) {
    if (state != LinkState.ready) return;
    for (final frame in encodeControl(message)) {
      unawaited(_transmit(frame));
    }
  }

  /// Espera por espaço na janela. Devolve false se a ligação tiver fechado.
  Future<bool> sendChunk(int id, Uint8List data) async {
    while (state == LinkState.ready && _inFlight + data.length > windowBytes) {
      final turn = Completer<void>();
      _waiting.add(turn);
      await turn.future;
    }
    if (state != LinkState.ready) return false;
    _inFlight += data.length;
    await _transmit(encodeChunk(id, data));
    return state == LinkState.ready;
  }

  void acked(Object? n) {
    if (n is! int || n <= 0) return;
    _inFlight = n > _inFlight ? 0 : _inFlight - n;
    if (_inFlight + ackBytes <= windowBytes) _wake();
  }

  void _wake() {
    final list = [..._waiting];
    _waiting.clear();
    for (final turn in list) {
      turn.complete();
    }
  }

  void close({bool tellPeer = true}) {
    if (state == LinkState.closed) return;
    state = LinkState.closed;
    _timer?.cancel();
    if (tellPeer) signal({'k': 'bye', 'sid': sid});
    final direct = _direct;
    _direct = null;
    unawaited(direct?.close());
    _wake();
    onClose(this);
  }
}
