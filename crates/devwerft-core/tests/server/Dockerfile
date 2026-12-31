# Ein leerer Linux-Server, wie ihn ein Anbieter übergibt: systemd, SSH mit Passwort,
# sonst nichts. Nur für Tests (ADR-0163).
ARG BASE=debian:13
FROM $BASE
RUN apt-get update \
  && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    systemd systemd-sysv dbus openssh-server sudo iproute2 ca-certificates curl procps \
  && rm -rf /var/lib/apt/lists/* \
  && echo 'root:nur-zum-testen' | chpasswd \
  && useradd -m -s /bin/bash betreiber && echo 'betreiber:nur-zum-testen' | chpasswd && usermod -aG sudo betreiber \
  && useradd -m -s /bin/bash gast && echo 'gast:nur-zum-testen' | chpasswd \
  && echo 'PermitRootLogin yes' >/etc/ssh/sshd_config.d/test.conf \
  && systemctl enable ssh
VOLUME /var/lib/docker /var/lib/containerd
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
