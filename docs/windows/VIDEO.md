# 아이폰 화면 재생 부품

직접 연결은 idevice 0.1.68의 build_screen_video_offer를 쓴다. 제안에는 H.264(123)도 있지만 HEVC(100) 대신 고르게 하는 인수가 없다. 수신부도 HevcDepacketizer만 쓴다. 아이폰이 H.264 단독 제안을 받아들이는지는 확인 전이다. USB Valeria의 AVC 인식과 구분한다.

- https://docs.rs/idevice/0.1.68/idevice/services/core_device/display_stream/
- https://ffmpeg.org/legal.html

MSYS2 UCRT64 x64에서 GCC, make, NASM, tar, sha256sum과 검증한 FFmpeg 7.1 계열 보안 수정 소스가 필요하다. 비어 있는 작업 폴더에서 bash /path/to/scripts/build-video.sh /path/to/ffmpeg.tar.xz SHA256을 실행한다. SHA256은 배포자가 검증한 원본 해시를 쓴다. 생성한 DLL 해시를 릴리스 빌드 환경 CHAK_VIDEO_SHA256에 지정하고 실행 파일과 같은 폴더에 chak-video-1.dll을 둔다. 시스템 이외 DLL 의존성이 없는지 확인한다. 외부에서 받은 DLL은 독립적으로 검증한 릴리스 해시와 대조한다.

FFmpeg © FFmpeg contributors, LGPL 2.1 이상. video.c도 LGPL 2.1 이상. 배포 시 해당 소스와 수정 사항, 빌드 스크립트, COPYING.LGPLv2.1, 재링크에 필요한 자료와 고지를 함께 제공한다. HEVC 특허는 별도 검토한다. 이번 작업에서 부품을 만들거나 받지 않았다.
