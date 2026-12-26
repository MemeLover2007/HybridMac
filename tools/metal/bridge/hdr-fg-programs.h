// The programs of HDR and frame generation together (`WINMAC_HDR_FG`, hdr-fg.h). Only the lines of a string: hdr-fg.h puts them behind those of the present
// step, of the marks (fg-marks.h) and of HDR output, all of whose fragments are ordinary functions there. So what a made picture is drawn with is what a real
// one is drawn with, and neither can be brighter than the other.
// A picture's codes as they are, for a target of its size in 16 bits. The program makes the 16 bits itself, to the nearest: left to the target, the card cuts
// the rest off, up to half a step of 10 bits and always downwards (measured on an M5 Pro).
@"fragment half4 hdr_keep(V v [[stage_in]], texture2d<float> plane [[texture(0)]]) { return half4(half3(plane.read(uint2(v.position.xy)).rgb), 1.0h); }\n"
// The interface over a made picture, without the marks that go, then each of those by itself (mk_rest_fragment and mk_fragment of fg-marks.h): once added up
// in light, once laid over it in its own codes (`WINMAC_HDR_LOOK`).
@"fragment float4 hdr_rest(V v [[stage_in]], texture2d<float> plane [[texture(0)]], device const uchar *goes [[buffer(0)]], constant MkAsk &a [[buffer(1)]],\n"
@"    constant HdrTable &t [[buffer(2)]]) {\n"
@"    return mk_goes(goes, a, v.uv) != 0u ? float4(0.0) : hdr_overlay(v, plane, t);\n"
@"}\n"
@"fragment float4 hdr_mark(MkV m [[stage_in]], texture2d<float> plane [[texture(0)]], device const uchar *goes [[buffer(0)]], constant MkAsk &a [[buffer(1)]],\n"
@"    constant HdrTable &t [[buffer(2)]]) {\n"
@"    V v; v.position = m.position; v.uv = m.uv;\n"
@"    return mk_goes(goes, a, m.uv) == m.id ? hdr_overlay(v, plane, t) : float4(0.0);\n"
@"}\n"
@"fragment float4 hdr_rest_codes(V v [[stage_in]], float4 under [[color(0)]], texture2d<float> plane [[texture(0)]], device const uchar *goes [[buffer(0)]],\n"
@"    constant MkAsk &a [[buffer(1)]], constant HdrTable &t [[buffer(2)]]) {\n"
@"    return mk_goes(goes, a, v.uv) != 0u ? under : hdr_overlay_codes(v, under, plane, t);\n"
@"}\n"
@"fragment float4 hdr_mark_codes(MkV m [[stage_in]], float4 under [[color(0)]], texture2d<float> plane [[texture(0)]], device const uchar *goes [[buffer(0)]],\n"
@"    constant MkAsk &a [[buffer(1)]], constant HdrTable &t [[buffer(2)]]) {\n"
@"    V v; v.position = m.position; v.uv = m.uv;\n"
@"    return mk_goes(goes, a, m.uv) == m.id ? hdr_overlay_codes(v, under, plane, t) : under;\n"
@"}\n"
