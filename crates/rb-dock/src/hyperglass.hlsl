// Optical HyperGlass HLSL shader matching RustyFiles's liquid-glass pipeline.
// Optical model based on tomacco/amazing-glass (MIT) and Jimenez 13-tap downsample.

cbuffer CB : register(b0)
{
    float4 uWin;    // xy: window size device px           zw: region texture size px (mip 0)
    float4 uReg;    // xy: crop origin in source px        zw: source texture size px
    float4 uShape;  // xy: half size CSS px   z: corner radius CSS px   w: s (device px per CSS px)
    float4 uA;      // x: depth (thickness)   y: bezel fraction   z: maxBezel CSS px   w: zoom
    float4 uB;      // x: dispersion          y: blur sigma CSS px   z: saturate   w: lum
    float4 uC;      // x: contrast            y: rim gain   z: rimWidth CSS px   w: shade (inner dark line)
    float4 uD;      // x: light angle deg     y: shadow opacity   z: shadow offset down CSS px   w: shadow reach CSS px
    float4 uTint;   // rgb, a
    float4 uPass;   // xy: source texel size (down pass) / rotation (crop pass)   zw: output size px (down pass)
    float4 uExt;    // z: region pad px
    float4 uSub;    // xy: shift of glass centre from window centre, device px
    float4 uOpt;    // y: edge frost fraction (0..1)   z: is_hdr (0/1)   w: sdr_white / 80.0
    float4 uEffect; // x: overall opacity multiplier (0..1)
};

static const float IOR = 1.5;
static const float3 LUMA_W = float3(0.2126, 0.7152, 0.0722);
static const float MAX_LOD = 8.0;

Texture2D<float4> tA  : register(t0);  // crop: desktop source; down/glass: region pyramid
Texture2D<float4> tUi : register(t1);  // premultiplied RGBA tiny-skia UI layer
SamplerState sLin : register(s0);      // linear, clamp, trilinear mips
SamplerState sAni : register(s1);      // anisotropic 16x, clamp

float3 TapCubic(float2 q)
{
    float2 c1 = floor(q - 0.5) + 0.5;
    float2 f = q - c1;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 t0 = (c1 - 1.0) / uWin.zw;
    float2 t3 = (c1 + 2.0) / uWin.zw;
    float2 t12 = (c1 + w2 / w12) / uWin.zw;
    float3 r = tA.SampleLevel(sLin, float2(t0.x, t0.y), 0).rgb * (w0.x * w0.y);
    r += tA.SampleLevel(sLin, float2(t12.x, t0.y), 0).rgb * (w12.x * w0.y);
    r += tA.SampleLevel(sLin, float2(t3.x, t0.y), 0).rgb * (w3.x * w0.y);
    r += tA.SampleLevel(sLin, float2(t0.x, t12.y), 0).rgb * (w0.x * w12.y);
    r += tA.SampleLevel(sLin, float2(t12.x, t12.y), 0).rgb * (w12.x * w12.y);
    r += tA.SampleLevel(sLin, float2(t3.x, t12.y), 0).rgb * (w3.x * w12.y);
    r += tA.SampleLevel(sLin, float2(t0.x, t3.y), 0).rgb * (w0.x * w3.y);
    r += tA.SampleLevel(sLin, float2(t12.x, t3.y), 0).rgb * (w12.x * w3.y);
    r += tA.SampleLevel(sLin, float2(t3.x, t3.y), 0).rgb * (w3.x * w3.y);
    return saturate(r);
}

float3 TapSmooth(float2 q, float2 gx, float2 gy, float major, float lodFrost)
{
    float2 uv = q / uWin.zw;
    float w = saturate(lodFrost * 2.0);
    float3 fr = 0;
    float3 sh = 0;
    if (w > 0.0)
        fr = tA.SampleLevel(sLin, uv, max(lodFrost, log2(max(major, 1.0)) - 1.0)).rgb;
    if (w < 1.0)
    {
        sh = tA.SampleGrad(sAni, uv, gx / uWin.zw, gy / uWin.zw).rgb;
        if (major < 1.5)
            sh = lerp(TapCubic(q), sh, smoothstep(1.05, 1.5, major));
    }
    return lerp(sh, fr, w);
}

float4 VSMain(uint id : SV_VertexID) : SV_Position
{
    float2 p = float2((id << 1) & 2, id & 2);
    return float4(p * float2(2, -2) + float2(-1, 1), 0, 1);
}

float4 PSCrop(float4 pos : SV_Position) : SV_Target
{
    float2 uv = (uReg.xy + pos.xy) / uReg.zw;
    if (uPass.x > 2.5)
        uv = float2(1.0 - uv.y, uv.x);
    else if (uPass.x > 1.5)
        uv = float2(1.0 - uv.x, 1.0 - uv.y);
    else if (uPass.x > 0.5)
        uv = float2(uv.y, 1.0 - uv.x);
    float4 c = tA.SampleLevel(sLin, uv, 0);
    if (uOpt.z > 0.5)
    {
        float3 l = saturate(c.rgb / max(uOpt.w, 0.01));
        float3 lo = l * 12.92;
        float3 hi = 1.055 * pow(l, 1.0 / 2.4) - 0.055;
        c = float4(lerp(hi, lo, step(l, 0.0031308)), 1.0);
    }
    return float4(c.rgb, 1.0);
}

// 13-tap Jimenez downsample for Gaussian-variance mip chain.
float4 PSDown(float4 pos : SV_Position) : SV_Target
{
    float2 uv = pos.xy / uPass.zw;
    float2 t = uPass.xy;
    float4 e = tA.SampleLevel(sLin, uv, 0);
    float4 a = tA.SampleLevel(sLin, uv + t * float2(-2,  2), 0);
    float4 b = tA.SampleLevel(sLin, uv + t * float2( 0,  2), 0);
    float4 c = tA.SampleLevel(sLin, uv + t * float2( 2,  2), 0);
    float4 d = tA.SampleLevel(sLin, uv + t * float2(-2,  0), 0);
    float4 f = tA.SampleLevel(sLin, uv + t * float2( 2,  0), 0);
    float4 g = tA.SampleLevel(sLin, uv + t * float2(-2, -2), 0);
    float4 h = tA.SampleLevel(sLin, uv + t * float2( 0, -2), 0);
    float4 i = tA.SampleLevel(sLin, uv + t * float2( 2, -2), 0);
    float4 j = tA.SampleLevel(sLin, uv + t * float2(-1,  1), 0);
    float4 k = tA.SampleLevel(sLin, uv + t * float2( 1,  1), 0);
    float4 l = tA.SampleLevel(sLin, uv + t * float2(-1, -1), 0);
    float4 m = tA.SampleLevel(sLin, uv + t * float2( 1, -1), 0);
    return e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
}

float ShapeDist(float2 p, float2 h, float r, out float2 n)
{
    float2 q = abs(p) - (h - r);
    float2 sg = float2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    if (q.x > 0.0 && q.y > 0.0)
    {
        float l = length(q);
        n = q / max(l, 1e-5) * sg;
        return l - r;
    }
    n = (q.x > q.y) ? float2(sg.x, 0.0) : float2(0.0, sg.y);
    return max(q.x, q.y) - r;
}

// Squircle bezel profile: vertical at edge (t=0), flat on top (t=1).
float HeightProfile(float t)
{
    float q = t * (4.0 - t * (6.0 - t * (4.0 - t)));
    return pow(max(q, 0.0), 0.25);
}

// Snell's law sideways displacement across glass thickness T (CSS px).
float RimShift(float t, float B, float T)
{
    if (t >= 1.0) return 0.0;
    float t0 = max(t, 0.001);
    float t1 = min(t0 + 0.001, 1.0);
    float slope = (HeightProfile(t1) - HeightProfile(t0)) / 0.001 * T / max(B, 1.0);
    float inc = atan(slope);
    float refr = asin(sin(inc) / IOR);
    return T * tan(inc - refr);
}

float SigmaToLod(float sigmaDevice)
{
    return min(log2(max(1.0, 1.2 * sigmaDevice)), MAX_LOD);
}

float3 ApplyGradeTint(float3 c, float sat, float lum, float con, float4 tint)
{
    float luma = dot(c, LUMA_W);
    c = saturate(lerp(float3(luma, luma, luma), c, sat));
    c = saturate(c * (lum * con) + 0.5 * (1.0 - con));
    return lerp(c, tint.rgb, tint.a);
}

float4 PSGlass(float4 pos : SV_Position) : SV_Target
{
    const float s = max(uShape.w, 0.5);
    float2 pw = pos.xy - uWin.xy * 0.5 - uSub.xy;   // device px from card centre
    float2 p = pw / s;                              // CSS px
    float2 h = uShape.xy;
    float r = min(uShape.z, min(h.x, h.y));
    float B = max(4.0, min(uA.z, min(2.0 * h.x, 2.0 * h.y) * uA.y));

    // Dual-normal SDF: depth from true outline radius r; bend/light direction from smoother rO.
    float rO = min(max(r, B), min(h.x, h.y));
    float2 n, nTrue;
    ShapeDist(p, h, rO, n);
    float D = -ShapeDist(p, h, r, nTrue);
    float cov = saturate(D * s + 0.5);

    // Compute un-dispersed sample position & fine derivatives outside branches.
    float T = B * uA.x;
    float tAll = saturate(D / B);
    float2 v0 = -n * RimShift(tAll, B, T);
    if (uA.w != 1.0) v0 += -p * (1.0 - 1.0 / uA.w);
    float2 q0 = pos.xy + uExt.z + v0 * s;
    float2 gx = ddx_fine(q0);
    float2 gy = ddy_fine(q0);
    float major = max(length(gx), length(gy));
    float glim = 48.0 / max(48.0, major);
    gx *= glim;
    gy *= glim;
    major *= glim;

    // Smoothstep outer drop shadow outside the glass silhouette.
    float sh = 0.0;
    [branch] if (uD.y > 0.0)
    {
        float2 n2;
        float d2 = ShapeDist(p - float2(0.0, uD.z), h, r, n2);
        float ts = saturate(d2 / max(uD.w, 0.01));
        sh = uD.y * (1.0 - ts * ts * (3.0 - 2.0 * ts)) * (1.0 - cov);
    }

    float3 col = 0;
    if (cov > 0.0)
    {
        float t = tAll;
        float rim = RimShift(t, B, T);
        float2 v = -n * rim;
        if (uA.w != 1.0) v += -p * (1.0 - 1.0 / uA.w);

        float2 rp = pos.xy + uExt.z;
        // Edge-to-center frost ramp: sharper refraction near the curved rim, full frost inside.
        float edgeFrost = lerp(uOpt.y, 1.0, smoothstep(0.0, 1.0, t));
        float lod = SigmaToLod(uB.y * s) * edgeFrost;
        float3 k = float3(1.0 + uB.x, 1.0, 1.0 - uB.x);

        float3 c;
        c.r = TapSmooth(rp + v * (k.r * s), gx, gy, major, lod).r;
        c.g = TapSmooth(rp + v * (k.g * s), gx, gy, major, lod).g;
        c.b = TapSmooth(rp + v * (k.b * s), gx, gy, major, lod).b;

        c = ApplyGradeTint(c, uB.z, uB.w, uC.x, uTint);

        // Directional -135 deg rim light, soft inner glow, and inner dark micro-bevel line.
        float ang = radians(uD.x);
        float2 L = float2(cos(ang), sin(ang));
        float facing = dot(n, L);
        float lit = pow(max(0.0, facing), 1.6);
        float back = pow(max(0.0, -facing), 2.2) * 0.55;
        float Dd = D * s;
        float rw = max(uC.z * s, 1.0);
        float glow = 0.55 * B * s;
        float aa = saturate(Dd + 1.0);
        float ln = exp(-(Dd / rw) * (Dd / rw)) * (0.22 + 0.78 * (lit + back));
        float soft = exp(-Dd / glow) * 0.22 * (lit + 0.6 * back);
        float alpha = min(1.0, (ln + soft) * aa * uC.y);
        float dz = (Dd - 1.6 * rw) / (0.9 * rw);
        float shade = exp(-dz * dz) * uC.w * aa * (1.0 - lit);
        c = lerp(c, float3(1, 1, 1), alpha);
        c = lerp(c, float3(0, 0, 0), shade);
        col = c;
    }

    float op = saturate(uEffect.x);
    float a = (cov + sh) * op;
    return float4(col * (cov * op), a);
}

float4 PSUi(float4 pos : SV_Position) : SV_Target
{
    float2 uv = pos.xy / uWin.xy;
    return tUi.SampleLevel(sLin, uv, 0) * saturate(uEffect.x);
}
