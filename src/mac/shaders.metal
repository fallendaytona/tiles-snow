// The same two programs as in ../shaders.hlsl: one draws every flake, the other every pile and every piece of one that is coming down.
#include <metal_stdlib>
using namespace metal;

struct Frame {
    float2 to_ndc;     // 2 / width, -2 / height
    float glide;       // 0..1 between the last two physics steps of the flakes
    float fine;        // the same for piles and loose snow, which can have a faster clock
    float cell;        // width of a pile column in px
    float px;          // size of one pixel of pixel snow
    uint win_count;
    uint pixels;
    float shade;
    float fade;        // 8-bit: how much closer to the deep color each px of a pile is than the one above it
    float2 unused;
    float4 top_color;
    float4 deep_color;
    float4 win[64];    // MAX_WINS windows, front to back: left, top, right, bottom
    float4 pile[480];  // MAX_PILES: left, base y, highest point, how many windows are in front of it
    uint4 span[480];   // first depth, columns, seed, 1 for a piece that is in the air
};

static float4 place(constant Frame& f, float2 px) { return float4(px * f.to_ndc + float2(-1, 1), 0, 1); }

static bool behind(constant Frame& f, float2 p, uint count) {
    bool hidden = false;
    for (uint i = 0; i < count; i++)
        hidden = hidden || (all(p >= f.win[i].xy) && all(p < f.win[i].zw));
    return hidden;
}

struct Flake {
    packed_float4 path;     // from x, y, to x, y
    packed_float2 half_;
    packed_float2 turn;
    packed_uchar4 color;
    packed_uchar4 tile;     // sprite, windows in front of it (+128: moves on the faster clock), width, height
};

struct FlakeOut {
    float4 pos [[position]];
    float3 uv;
    float4 color [[flat]];
    uint clip_ [[flat]];
};

vertex FlakeOut flake_vs(uint v [[vertex_id]], uint id [[instance_id]], constant Frame& frame [[buffer(0)]], const device Flake* flakes [[buffer(1)]]) {
    Flake f = flakes[id];
    float4 path = f.path, color = float4(uchar4(f.color)) / 255;
    uint4 tile = uint4(uchar4(f.tile));
    float2 corner = float2(v & 1, v >> 1);
    float2 o = (corner * 2 - 1) * float2(f.half_);
    float c, s = sincos(mix(f.turn[0], f.turn[1], frame.glide), c);
    FlakeOut r;
    r.pos = place(frame, mix(path.xy, path.zw, tile.y & 128 ? frame.fine : frame.glide) + float2(o.x * c - o.y * s, o.x * s + o.y * c));
    r.uv = float3(corner * float2(tile.zw) / 16.0, tile.x);
    r.color = float4(color.rgb * color.a, color.a);
    r.clip_ = min(tile.y & 127, frame.win_count);
    return r;
}

fragment float4 flake_ps(FlakeOut f [[stage_in]], constant Frame& frame [[buffer(0)]], texture2d_array<float> sprites [[texture(0)]]) {
    constexpr sampler smp(filter::linear, mip_filter::linear, address::clamp_to_edge);
    float2 t = f.uv.xy * 16;
    float2 step_ = fwidth(t);
    if (frame.pixels) {
        // Hard pixels, but with their edges blended over exactly one screen pixel, so they glide instead of jumping.
        float2 seam = floor(t + 0.5);
        t = seam + clamp((t - seam) / step_, -0.5, 0.5);
    }
    float4 c = sprites.sample(smp, t / 16, uint(f.uv.z)) * f.color;
    if (behind(frame, f.pos.xy, f.clip_)) discard_fragment();
    return c;
}

struct PileOut {
    float4 pos [[position]];
    uint id [[flat]];
};

vertex PileOut pile_vs(uint v [[vertex_id]], uint id [[instance_id]], constant Frame& f [[buffer(0)]]) {
    float2 corner = float2(v & 1, v >> 1);
    PileOut r;
    r.pos = place(f, float2(f.pile[id].x + corner.x * f.span[id].y * f.cell, f.pile[id].y - (1 - corner.y) * (f.pile[id].z + 2)));
    r.id = id;
    return r;
}

static float hash(uint2 k, uint seed) {
    uint n = k.x * 1973u + k.y * 9277u + seed * 26699u;
    n = (n ^ (n >> 13)) * 1274126177u;
    return ((n ^ (n >> 16)) & 0xffffu) / 65535.0;
}

// 8-bit snow mixes the shades between its two colors out of dots in this pattern.
constant float dots[16] = { 0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5 };

// The depth of each pile column, one physics step ago and now; for a piece its lower and upper edge
typedef const device float2* Depths;

static float2 column(Depths depths, uint4 s, int i) { return depths[s.x + clamp(i, 0, (int)s.y - 1)]; }

// How high the snow starts and ends `x` columns from the left end. Straight lines join the middles of the columns.
static float2 edges(Depths depths, float fine, uint4 s, float x) {
    int i = (int)floor(x - 0.5);
    float2 d = mix(column(depths, s, i), column(depths, s, i + 1), fract(x - 0.5));
    return s.w ? d : float2(0, mix(d.x, d.y, fine));
}

fragment float4 pile_ps(PileOut p [[stage_in]], constant Frame& f [[buffer(0)]], Depths depths [[buffer(1)]]) {
    float4 at = f.pile[p.id];
    uint4 s = f.span[p.id];
    float2 d = float2(p.pos.x - at.x, at.y - p.pos.y);    // from the left end, and up from the base
    float4 c;
    if (f.pixels) {
        int2 k = int2(floor(d / f.px));
        int2 e = int2(floor(edges(depths, f.fine, s, (k.x + 0.5) * f.px / f.cell) / f.px + 0.5));
        if (k.y < e.x || k.y >= e.y) discard_fragment();
        int deep = e.y - k.y - 1;
        float tone = deep * 0.10 + (hash(uint2(k), s.z) - 0.35) * f.shade * 0.8;
        if (f.pixels == 1)
            tone = deep * f.fade + (dots[(uint)k.y % 4 * 4 + (uint)k.x % 4] / 15 - 0.5) * f.shade * 1.2 > 0.5;
        c = float4(mix(f.top_color.rgb, f.deep_color.rgb, saturate(tone)), 1);
    } else {
        float x = d.x / f.cell;
        float2 e = edges(depths, f.fine, s, x);
        float cover = saturate(e.y - d.y + 0.5) * saturate((e.y - e.x) * 1.5);
        if (s.w) cover *= saturate(d.y - e.x + 0.5);
        float grain = (hash(uint2(max(d, 0)), s.z) - 0.5) * 0.10;
        // Shaded by the height all around, or every bump would throw a streak down through the pile.
        float around = min(e.y, (e.y + edges(depths, f.fine, s, x - 2).y + edges(depths, f.fine, s, x + 2).y + edges(depths, f.fine, s, x - 5).y + edges(depths, f.fine, s, x + 5).y) / 5);
        c = float4(mix(f.top_color.rgb, f.deep_color.rgb, saturate((around - d.y - 1) / 30.0 + grain)), 1) * cover;
    }
    if (behind(f, p.pos.xy, min((uint)at.w, f.win_count))) discard_fragment();
    return c;
}
