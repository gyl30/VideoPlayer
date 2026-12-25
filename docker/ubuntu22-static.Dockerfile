FROM ubuntu:22.04

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    binutils \
    ca-certificates \
    cmake \
    curl \
    dpkg-dev \
    ffmpeg \
    file \
    fonts-noto-cjk \
    libasound2-dev \
    libass-dev \
    libdecor-0-dev \
    libdrm-dev \
    libgbm-dev \
    libgl1-mesa-dev \
    libpulse-dev \
    libudev-dev \
    libwayland-dev \
    libx11-dev \
    libxcursor-dev \
    libxext-dev \
    libxfixes-dev \
    libxi-dev \
    libxinerama-dev \
    libxkbcommon-dev \
    libxrandr-dev \
    libxss-dev \
    libxt-dev \
    ninja-build \
    nasm \
    pkg-config \
    qt6-base-dev \
    qt6-base-dev-tools \
    qt6-qpa-plugins \
    libqt6opengl6-dev \
    libqt6svg6-dev \
    zlib1g-dev \
    && rm -rf /var/lib/apt/lists/*

ENV MEDIA_PREFIX=/opt/videoplayer-media

RUN curl -fsSL https://ffmpeg.org/releases/ffmpeg-7.1.2.tar.xz -o /tmp/ffmpeg.tar.xz \
    && echo '089bc60fb59d6aecc5d994ff530fd0dcb3ee39aa55867849a2bbc4e555f9c304  /tmp/ffmpeg.tar.xz' | sha256sum -c - \
    && mkdir /tmp/ffmpeg-src \
    && tar -xJf /tmp/ffmpeg.tar.xz --strip-components=1 -C /tmp/ffmpeg-src \
    && cd /tmp/ffmpeg-src \
    && ./configure \
        --prefix="$MEDIA_PREFIX" \
        --enable-static \
        --disable-shared \
        --disable-programs \
        --disable-doc \
        --disable-debug \
        --disable-autodetect \
        --enable-pic \
    && make -j"$(nproc)" \
    && make install \
    && rm -rf /tmp/ffmpeg-src /tmp/ffmpeg.tar.xz

RUN curl -fsSL https://www.libsdl.org/release/SDL2-2.32.10.tar.gz -o /tmp/sdl2.tar.gz \
    && echo '5f5993c530f084535c65a6879e9b26ad441169b3e25d789d83287040a9ca5165  /tmp/sdl2.tar.gz' | sha256sum -c - \
    && mkdir /tmp/sdl2-src \
    && tar -xzf /tmp/sdl2.tar.gz --strip-components=1 -C /tmp/sdl2-src \
    && cmake -S /tmp/sdl2-src -B /tmp/sdl2-build -G Ninja \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX="$MEDIA_PREFIX" \
        -DSDL_SHARED=OFF \
        -DSDL_STATIC=ON \
        -DSDL_TEST=OFF \
        -DSDL_TESTS=OFF \
    && cmake --build /tmp/sdl2-build --parallel \
    && cmake --install /tmp/sdl2-build \
    && rm -rf /tmp/sdl2-src /tmp/sdl2-build /tmp/sdl2.tar.gz

ENV PKG_CONFIG_LIBDIR=/opt/videoplayer-media/lib/pkgconfig:/opt/videoplayer-media/share/pkgconfig

WORKDIR /src
COPY . /src

RUN cmake -S . -B build-ubuntu22-static -G Ninja \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_PREFIX_PATH="$MEDIA_PREFIX" \
        -DSDL2_DIR="$MEDIA_PREFIX/lib/cmake/SDL2" \
        -DVIDEOPLAYER_STATIC_MEDIA=ON \
    && cmake --build build-ubuntu22-static --parallel \
    && ctest --test-dir build-ubuntu22-static --output-on-failure \
    && cpack --config build-ubuntu22-static/CPackConfig.cmake -B dist-ubuntu22-static

CMD ["bash"]
