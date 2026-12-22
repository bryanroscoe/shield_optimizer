# Runtime libraries for Google's Android Emulator. The SDK itself is mounted, not copied.
# Used when this user can't open /dev/kvm directly; the Docker daemon can.
FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends \
    libasound2t64 libdbus-1-3 libdrm2 libgbm1 libgl1 libegl1 libnss3 libpulse0 libx11-6 libx11-xcb1 \
    libxcb-cursor0 libxcb1 libxcomposite1 libxcursor1 libxdamage1 libxext6 libxfixes3 libxi6 \
    libxkbcommon0 libxkbfile1 libxrandr2 libxrender1 libxtst6 ca-certificates \
  && rm -rf /var/lib/apt/lists/*
