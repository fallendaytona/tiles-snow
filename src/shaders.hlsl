// Two small programs: one draws every flake, the other draws every pile.

#define MAX_WINS 64

cbuffer Frame : register(b0) {
    float2 to_ndc;     // 2 / width, -2 / height
    float glide;       // 0..1 between the last two physics steps
    float cell;        // width of a pile column in px
    uint win_count;
    uint pixels;
    float shade;
    float fade;        // 8-bit: how much closer to the deep color each pixel of a pile is than the one above it
    float4 top_color;
    float4 deep_color;
    float4 win[MAX_WINS];         // windows, front to back: left, top, right, bottom
    float4 pile[MAX_WINS + 1];    // left, base y, highest point, how many windows are in front of it
    uint4 span[MAX_WINS + 1];     // first depth, columns, seed
};

Texture2DArray<float4> sprites : register(t0);
Buffer<float2> depths : register(t1);    // of each pile column, one physics step ago and now
SamplerState smp : register(s0);

float4 place(float2 px) { return float4(px * to_ndc + float2(-1, 1), 0, 1); }

bool behind(float2 p, uint count) {
    bool hidden = false;
    for (uint i = 0; i < count; i++)
        hidden = hidden || (all(p >= win[i].xy) && all(p < win[i].zw));
    return hidden;
}

struct Flake {
    float4 path : PATH;     // from x, y, to x, y
    float2 half_ : HALF;
    float2 turn : TURN;
    float4 color : COLOR;
    uint4 tile : TILE;      // sprite, hidden behind windows?, width, height
};

struct FlakeOut {
    float4 pos : SV_Position;
    float3 uv : UV;
    nointerpolation float4 color : COLOR;
    nointerpolation uint clip_ : CLIP;
};

FlakeOut flake_vs(Flake f, uint v : SV_VertexID) {
    float2 corner = float2(v & 1, v >> 1);
    float2 o = (corner * 2 - 1) * f.half_;
    float s, c;
    sincos(lerp(f.turn.x, f.turn.y, glide), s, c);
    FlakeOut r;
    r.pos = place(lerp(f.path.xy, f.path.zw, glide) + float2(o.x * c - o.y * s, o.x * s + o.y * c));
    r.uv = float3(corner * f.tile.zw / 16.0, f.tile.x);
    r.color = float4(f.color.rgb * f.color.a, f.color.a);
    r.clip_ = f.tile.y ? win_count : 0;
    return r;
}

float4 flake_ps(FlakeOut f) : SV_Target {
    float2 t = f.uv.xy * 16;
    float2 step_ = fwidth(t);
    if (pixels) {
        // Hard pixels, but with their edges blended over exactly one screen pixel, so they glide instead of jumping.
        float2 seam = floor(t + 0.5);
        t = seam + clamp((t - seam) / step_, -0.5, 0.5);
    }
    float4 c = sprites.Sample(smp, float3(t / 16, f.uv.z)) * f.color;
    if (behind(f.pos.xy, f.clip_)) discard;
    return c;
}

struct PileOut {
    float4 pos : SV_Position;
    nointerpolation uint id : ID;
};

PileOut pile_vs(uint v : SV_VertexID, uint id : SV_InstanceID) {
    float2 corner = float2(v & 1, v >> 1);
    PileOut r;
    r.pos = place(float2(pile[id].x + corner.x * span[id].y * cell, pile[id].y - (1 - corner.y) * (pile[id].z + 2)));
    r.id = id;
    return r;
}

float hash(uint2 k, uint seed) {
    uint n = k.x * 1973u + k.y * 9277u + seed * 26699u;
    n = (n ^ (n >> 13)) * 1274126177u;
    return ((n ^ (n >> 16)) & 0xffffu) / 65535.0;
}

// 8-bit snow mixes the shades between its two colors out of dots in this pattern.
static const float dots[16] = { 0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5 };

float depth(uint4 s, int i) {
    float2 d = depths[s.x + clamp(i, 0, (int)s.y - 1)];
    return lerp(d.x, d.y, glide);
}

float4 pile_ps(PileOut p) : SV_Target {
    float4 at = pile[p.id];
    uint4 s = span[p.id];
    float x = (p.pos.x - at.x) / cell;
    float up = at.y - p.pos.y;
    float4 c;
    if (pixels) {
        uint2 k = uint2(x, up / cell);
        float high = floor(depth(s, k.x) / cell + 0.5);
        if (k.y >= high) discard;
        float deep = high - k.y - 1;
        float tone = deep * 0.10 + (hash(k, s.z) - 0.35) * shade * 0.8;
        if (pixels == 1)
            tone = deep * fade + (dots[k.y % 4 * 4 + k.x % 4] / 15 - 0.5) * shade * 1.2 > 0.5;
        c = float4(lerp(top_color.rgb, deep_color.rgb, saturate(tone)), 1);
    } else {
        int i = (int)floor(x - 0.5);
        float high = lerp(depth(s, i), depth(s, i + 1), frac(x - 0.5));
        float cover = saturate(high - up + 0.5) * saturate(high * 1.5);
        float grain = (hash(uint2(p.pos.x - at.x, up), s.z) - 0.5) * 0.10;
        // Shaded by the height all around, or every bump would throw a streak down through the pile.
        float around = min(high, (high + depth(s, i - 3) + depth(s, i + 4) + depth(s, i - 7) + depth(s, i + 8)) / 5);
        c = float4(lerp(top_color.rgb, deep_color.rgb, saturate((around - up - 1) / 30.0 + grain)), 1) * cover;
    }
    if (behind(p.pos.xy, (uint)at.w)) discard;
    return c;
}
