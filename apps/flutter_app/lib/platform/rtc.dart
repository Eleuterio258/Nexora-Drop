import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_webrtc/flutter_webrtc.dart';

import '../core/link.dart';
import '../core/protocol.dart';

/// Canal de dados WebRTC, compatível com o do navegador.
class RtcChannel extends DirectChannel {
  final List<dynamic> _iceServers;
  Future<RTCPeerConnection>? _opening;
  RTCDataChannel? _channel;
  bool _closed = false;

  RtcChannel(this._iceServers);

  Future<RTCPeerConnection> _connection() => _opening ??= () async {
    final pc = await createPeerConnection({'iceServers': _iceServers, 'sdpSemantics': 'unified-plan'});
    pc.onIceCandidate = (c) {
      if (_closed || (c.candidate ?? '').isEmpty) return;
      onCandidate?.call({'candidate': c.candidate, 'sdpMid': c.sdpMid, 'sdpMLineIndex': c.sdpMLineIndex});
    };
    pc.onDataChannel = _bind;
    pc.onConnectionState = (state) {
      if (state == RTCPeerConnectionState.RTCPeerConnectionStateFailed) _lost();
    };
    return pc;
  }();

  void _bind(RTCDataChannel channel) {
    _channel = channel;
    channel.onMessage = (m) {
      if (!_closed && m.isBinary) onData?.call(m.binary);
    };
    void check(RTCDataChannelState? state) {
      if (_closed) return;
      if (state == RTCDataChannelState.RTCDataChannelOpen) onOpen?.call();
      if (state == RTCDataChannelState.RTCDataChannelClosed) _lost();
    }

    channel.onDataChannelState = check;
    // Em quem recebe, o canal pode já vir aberto.
    if (channel.state == RTCDataChannelState.RTCDataChannelOpen) check(channel.state);
  }

  void _lost() {
    if (!_closed) onClosed?.call();
  }

  static Json _describe(RTCSessionDescription d) => {'type': d.type, 'sdp': d.sdp};
  static RTCSessionDescription _description(Json d) => RTCSessionDescription(d['sdp'] as String, d['type'] as String);

  @override
  Future<Json> createOffer() async {
    final pc = await _connection();
    _bind(await pc.createDataChannel('nexora', RTCDataChannelInit()..ordered = true));
    final offer = await pc.createOffer({});
    await pc.setLocalDescription(offer);
    return _describe(offer);
  }

  @override
  Future<Json> acceptOffer(Json description) async {
    final pc = await _connection();
    await pc.setRemoteDescription(_description(description));
    final answer = await pc.createAnswer({});
    await pc.setLocalDescription(answer);
    return _describe(answer);
  }

  @override
  Future<void> acceptAnswer(Json description) async =>
      (await _connection()).setRemoteDescription(_description(description));

  @override
  Future<void> addCandidate(Json c) async => (await _connection()).addCandidate(
    RTCIceCandidate(c['candidate'] as String?, c['sdpMid'] as String?, c['sdpMLineIndex'] as int?),
  );

  @override
  Future<void> send(Uint8List data) => _channel!.send(RTCDataChannelMessage.fromBinary(data));

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    try {
      await _channel?.close();
      await (await _opening)?.close();
    } catch (_) {
      // já estava fechado
    }
  }
}
