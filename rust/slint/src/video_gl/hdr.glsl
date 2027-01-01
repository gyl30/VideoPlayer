// 与 player_ffmpeg::playback::ToneMap 共用 SDR 白点、BT.2020 矩阵和高光压缩曲线。
uniform float peak;
uniform bool hlg;

vec3 toneMap(vec3 rgb) {
    vec3 v = clamp(rgb, 0.0, 1.0);
    vec3 light;
    if (hlg) {
        vec3 high = (exp((v - 0.5599107) / 0.17883277) + 0.28466892) / 12.0;
        light = mix(v * v / 3.0, high, greaterThan(v, vec3(0.5)));
        float luma = dot(light, vec3(0.2627, 0.6780, 0.0593));
        light *= pow(max(luma, 0.000001), 0.2) * peak;
    } else {
        vec3 p = pow(v, vec3(32.0 / 2523.0));
        vec3 linear = max(p - 3424.0 / 4096.0, 0.0) / (2413.0 / 128.0 - 2392.0 / 128.0 * p);
        light = pow(linear, vec3(16384.0 / 2610.0)) * (10000.0 / 203.0);
    }
    vec3 sdr = vec3(dot(light, vec3(1.6605, -0.5876, -0.0728)),
                    dot(light, vec3(-0.1246, 1.1329, -0.0083)),
                    dot(light, vec3(-0.0182, -0.1006, 1.1187)));
    float level = max(sdr.r, max(sdr.g, sdr.b));
    const float j = 0.3;
    if (level > j && peak > 1.0) {
        float a = -j * j * (peak - 1.0) / (j * j - 2.0 * j + peak);
        float b = (j * j - 2.0 * j * peak + peak) / (peak - 1.0);
        sdr *= (b + j) * (b + j) / (b - a) * (level + a) / (level + b) / level;
    }
    return pow(clamp(sdr, 0.0, 1.0), vec3(1.0 / 2.2));
}
