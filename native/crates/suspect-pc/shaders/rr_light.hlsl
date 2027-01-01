// The picture as Ray Reconstruction gets it while the engine's reflection filters are off, and where it should not trust earlier frames
// (src/render/rr/light.rs).
// From larp-more-better v0.8.1 and VODKA, whose raw reflections are by Beer (GPL-3.0-or-later), extended with temporal moving-shadow
// disocclusion reactivity on static surfaces whose own motion vector is the ground's.
//
//   dxc -T cs_6_0 -E main -Fo rr_light.dxil rr_light.hlsl
//
// A value no light has (not a number, endless, less than nothing) would stay in what the library keeps of earlier frames and spread there.
// A lone bright spark among dark points is one lucky ray: the mask says not to keep it.
// And where an entire 3x3 patch on the same static surface (same depth, uniform motion vector) jumps together from dark shadow to sunlight
// (or sunlight to shadow), a moving caster's shadow has just uncovered or covered ground whose own motion vector is zero: the mask tells
// Ray Reconstruction to drop the stale shadow history at once instead of trailing speckled shadow grain behind moving vehicles.
cbuffer Constants : register(b0) {
    uint width;
    uint height;
    // The engine has a mask of its own: that is taken for sparks.
    uint has_mask;
    // Bit 0: motion/depth inputs bound; Bit 1: history valid; Bit 2: reversed-Z depth.
    uint marks;
    float2 mv_scale;
    float inv_exposure;
};

#define HAS_MOTION 1u
#define VALID_HIST 2u
#define INVERTED   4u

Texture2D<float4> color_in   : register(t0);
Texture2D<float>  mask_in    : register(t1);
Texture2D<float>  depth_in   : register(t2);
Texture2D<float2> vectors_in : register(t3);

RWTexture2D<float4>      color_out   : register(u0);
RWTexture2D<unorm float> mask_out    : register(u1);
RWTexture2D<uint>        hist_before : register(u2);
RWTexture2D<uint>        hist_after  : register(u3);

// The light from which a point can be a spark, and how much more makes it a whole one.
static const float SPARK = 4.0;
static const float WHOLE = 12.0;
static const float DEPTH_PLANE = 0.03;
static const float TEMPORAL_DEPTH_NEAR = 0.12;

bool is_finite_f(float v) {
    return (asuint(v) & 0x7f800000u) != 0x7f800000u;
}

float clean(float v) {
    return is_finite_f(v) && v > 0.0 ? min(v, 65000.0) : 0.0;
}

float3 light(int2 at) {
    float3 c = color_in.Load(int3(at, 0)).rgb;
    return float3(clean(c.r), clean(c.g), clean(c.b));
}

float bright(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

uint encode_depth15(float d) {
    float lin = saturate((marks & INVERTED) != 0u ? d : 1.0 - d);
    return f32tof16(lin) & 0x7fffu;
}

float decode_depth15(uint word) {
    return f16tof32((word >> 16) & 0x7fffu);
}

float decode_luma16(uint word) {
    return f16tof32(word & 0x7fffu);
}

float spark(int2 id, float here) {
    if (here <= SPARK) {
        return 0.0;
    }
    float sum = 0.0;
    float count = 0.0;
    [unroll] for (int y = -1; y <= 1; ++y) {
        [unroll] for (int x = -1; x <= 1; ++x) {
            int2 q = id + int2(x, y);
            if ((x == 0 && y == 0) || any(q < 0) || q.x >= int(width) || q.y >= int(height)) {
                continue;
            }
            sum += bright(light(q));
            count += 1.0;
        }
    }
    float contrast = saturate((here / max(sum / max(count, 1.0), 0.25) - 2.5) / 1.5);
    return saturate((here - SPARK) / WHOLE) * 0.85 * contrast;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) {
        return;
    }
    int2 p = int2(id.xy);
    int2 last = int2(int(width) - 1, int(height) - 1);
    float3 c = light(p);
    color_out[p] = float4(c, 1.0);

    float shadow_mask = 0.0;
    if ((marks & HAS_MOTION) != 0u) {
        float d = depth_in.Load(int3(p, 0)).x;
        uint deep15 = encode_depth15(d);
        float z = f16tof32(deep15);

        float cur_sum = 0.0;
        float cur_cnt = 0.0;
        float cur_z[9];
        float cur_lumas[9];
        bool  cur_plane[9];

        if (z > 1e-6) {
            int idx = 0;
            [unroll] for (int dy = -1; dy <= 1; ++dy) {
                [unroll] for (int dx = -1; dx <= 1; ++dx) {
                    int2 np = clamp(p + int2(dx, dy), int2(0, 0), last);
                    float nd = depth_in.Load(int3(np, 0)).x;
                    cur_z[idx] = f16tof32(encode_depth15(nd));
                    cur_lumas[idx] = bright(light(np)) * inv_exposure;
                    ++idx;
                }
            }
            float dx_r = cur_z[5] - z;
            float dx_l = z - cur_z[3];
            float gx = clamp(abs(dx_r) < abs(dx_l) ? dx_r : dx_l, -0.15 * z, 0.15 * z);
            float dy_d = cur_z[7] - z;
            float dy_u = z - cur_z[1];
            float gy = clamp(abs(dy_d) < abs(dy_u) ? dy_d : dy_u, -0.25 * z, 0.25 * z);

            idx = 0;
            [unroll] for (int dy = -1; dy <= 1; ++dy) {
                [unroll] for (int dx = -1; dx <= 1; ++dx) {
                    float nz = cur_z[idx];
                    float ez = z + float(dx) * gx + float(dy) * gy;
                    bool same_plane = nz > 1e-6 && abs(nz - ez) <= DEPTH_PLANE * max(z, nz);
                    cur_plane[idx] = same_plane;
                    if (same_plane) {
                        cur_sum += cur_lumas[idx];
                        cur_cnt += 1.0;
                    }
                    ++idx;
                }
            }
        } else {
            [unroll] for (int i = 0; i < 9; ++i) {
                cur_z[i] = 0.0;
                cur_lumas[i] = 0.0;
                cur_plane[i] = false;
            }
        }

        float cur_box = cur_cnt > 0.0 ? (cur_sum / cur_cnt) : (bright(c) * inv_exposure);

        if ((marks & VALID_HIST) != 0u && z > 1e-6 && cur_cnt >= 5.0) {
            float2 raw_mv = vectors_in.Load(int3(p, 0)).xy;
            if (is_finite_f(raw_mv.x) && is_finite_f(raw_mv.y)) {
                float2 mv = raw_mv * mv_scale;
                float2 at = float2(p) + 0.5 + mv;
                if (all(at >= 0.0) && all(at < float2(width, height))) {
                    int2 q = int2(at);
                    uint prev_center = hist_before[q];
                    float prev_z = decode_depth15(prev_center);
                    if (prev_z > 1e-6 && abs(z - prev_z) <= TEMPORAL_DEPTH_NEAR * max(z, prev_z)) {
                        uint  prev_w[9];
                        float prev_nz[9];
                        int idx = 0;
                        [unroll] for (int dy = -1; dy <= 1; ++dy) {
                            [unroll] for (int dx = -1; dx <= 1; ++dx) {
                                int2 nq = clamp(q + int2(dx, dy), int2(0, 0), last);
                                uint nw = hist_before[nq];
                                prev_w[idx] = nw;
                                prev_nz[idx] = decode_depth15(nw);
                                ++idx;
                            }
                        }
                        float pdx_r = prev_nz[5] - prev_z;
                        float pdx_l = prev_z - prev_nz[3];
                        float pgx = clamp(abs(pdx_r) < abs(pdx_l) ? pdx_r : pdx_l, -0.15 * prev_z, 0.15 * prev_z);
                        float pdy_d = prev_nz[7] - prev_z;
                        float pdy_u = prev_z - prev_nz[1];
                        float pgy = clamp(abs(pdy_d) < abs(pdy_u) ? pdy_d : pdy_u, -0.25 * prev_z, 0.25 * prev_z);

                        float prev_sum = 0.0;
                        float prev_cnt = 0.0;
                        uint up_agree = 0u;
                        uint down_agree = 0u;
                        uint valid_pairs = 0u;
                        idx = 0;
                        [unroll] for (int dy = -1; dy <= 1; ++dy) {
                            [unroll] for (int dx = -1; dx <= 1; ++dx) {
                                int2 np = clamp(p + int2(dx, dy), int2(0, 0), last);
                                float2 nmv_raw = vectors_in.Load(int3(np, 0)).xy;
                                float2 nmv = (is_finite_f(nmv_raw.x) && is_finite_f(nmv_raw.y)) ? (nmv_raw * mv_scale) : mv;
                                float npz = prev_nz[idx];
                                float prev_ez = prev_z + float(dx) * pgx + float(dy) * pgy;
                                bool prev_same = npz > 1e-6 && abs(npz - prev_ez) <= DEPTH_PLANE * max(prev_z, npz);
                                bool uniform_mv = dot(nmv - mv, nmv - mv) <= 1.5;
                                if (cur_plane[idx] && prev_same && uniform_mv) {
                                    float pl = decode_luma16(prev_w[idx]);
                                    float cl = cur_lumas[idx];
                                    prev_sum += pl;
                                    prev_cnt += 1.0;
                                    ++valid_pairs;
                                    if (cl > 1.26 * pl + 0.004) {
                                        ++up_agree;
                                    } else if (pl > 1.26 * cl + 0.004) {
                                        ++down_agree;
                                    }
                                }
                                ++idx;
                            }
                        }
                        if (valid_pairs >= 5u && (up_agree >= 5u || down_agree >= 5u)) {
                            float prev_box = prev_sum / max(prev_cnt, 1.0);
                            float hi = max(cur_box, prev_box);
                            float lo = max(min(cur_box, prev_box), 0.003);
                            float ratio = hi / lo;
                            shadow_mask = saturate((ratio - 1.24) * 1.10) * 0.92;
                        }
                    }
                }
            }
        }

        hist_after[p] = (f32tof16(min(cur_box, 65000.0)) & 0x7fffu) | (deep15 << 16);
    }

    float base_mask = has_mask != 0u ? saturate(mask_in[p]) : spark(p, bright(c));
    mask_out[p] = max(base_mask, shadow_mask);
}
