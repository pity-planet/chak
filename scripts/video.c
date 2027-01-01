/* SPDX-License-Identifier: LGPL-2.1-or-later */
#include <libavcodec/avcodec.h>
#include <libswscale/swscale.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    AVCodecContext *decoder;
    AVFrame *picture;
    struct SwsContext *scale;
} Video;

__declspec(dllexport) void video_close(Video *v) {
    if (!v) return;
    sws_freeContext(v->scale);
    av_frame_free(&v->picture);
    avcodec_free_context(&v->decoder);
    free(v);
}

__declspec(dllexport) Video *video_open(void) {
    const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_HEVC);
    if (!codec) return NULL;
    Video *v = calloc(1, sizeof(*v));
    if (!v) return NULL;
    v->decoder = avcodec_alloc_context3(codec);
    v->picture = av_frame_alloc();
    if (v->decoder && v->picture) {
        v->decoder->max_pixels = 4096 * 4096;
        v->decoder->thread_count = 2;
        v->decoder->thread_type = FF_THREAD_SLICE;
        if (avcodec_open2(v->decoder, codec, NULL) == 0) return v;
    }
    video_close(v);
    return NULL;
}

__declspec(dllexport) int video_feed(Video *v, const unsigned char *p, int n, unsigned char *out, int side) {
    if (!v || !p || !out || n > 16 * 1024 * 1024 || n <= 0 || side <= 0 || side > 4096) return -1;
    AVPacket *packet = av_packet_alloc();
    if (!packet || av_new_packet(packet, n) < 0) {
        av_packet_free(&packet);
        return -1;
    }
    memcpy(packet->data, p, n);
    int r = avcodec_send_packet(v->decoder, packet);
    av_packet_free(&packet);
    if (r < 0) return -1;
    int shown = 0;
    AVFrame *f = v->picture;
    while ((r = avcodec_receive_frame(v->decoder, f)) == 0) {
        if (f->width < 1 || f->height < 1 || f->width > 4096 || f->height > 4096) return -1;
        int longest = f->width > f->height ? f->width : f->height;
        int w = (side * f->width + longest / 2) / longest;
        int h = (side * f->height + longest / 2) / longest;
        if (!w || !h) return -1;
        v->scale = sws_getCachedContext(v->scale, f->width, f->height, f->format,
            w, h, AV_PIX_FMT_BGRA, SWS_BILINEAR, NULL, NULL, NULL);
        if (!v->scale) return -1;
        memset(out, 0, side * side * 4);
        unsigned char *dst[4] = {out + 4 * (((side - h) / 2) * side + (side - w) / 2)};
        int pitch[4] = {side * 4};
        if (sws_scale(v->scale, (const uint8_t *const *)f->data, f->linesize, 0, f->height, dst, pitch) != h) return -1;
        shown = 1;
    }
    return r == AVERROR(EAGAIN) ? shown : -1;
}
