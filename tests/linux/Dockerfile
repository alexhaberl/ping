ARG BASE=debian:12
FROM ${BASE}

# Use the distribution's X server and software OpenGL driver.
RUN if command -v apt-get >/dev/null; then \
        apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
            desktop-file-utils xvfb xauth libegl1 libegl-mesa0 libgl1 libglx-mesa0 \
            libgl1-mesa-dri libxkbcommon-x11-0 libxcursor1 libxi6 libxrandr2; \
    else \
        dnf install -y --setopt=install_weak_deps=False \
            desktop-file-utils xorg-x11-server-Xvfb xorg-x11-xauth mesa-libEGL mesa-libGL \
            mesa-dri-drivers libxkbcommon-x11 libXcursor libXi libXrandr tar gzip; \
    fi

COPY package.sh /test.sh
USER 1000:1000
ENV LIBGL_ALWAYS_SOFTWARE=1
ENTRYPOINT ["sh", "/test.sh"]
