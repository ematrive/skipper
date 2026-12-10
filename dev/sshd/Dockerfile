FROM alpine:3.22
RUN apk add --no-cache openssh-server bash tmux gzip git mysql-client mariadb-connector-c postgresql16-client php84 \
 && ln -s /usr/bin/php84 /usr/bin/php \
 && adduser -D -s /bin/bash dev \
 && passwd -u dev \
 && ssh-keygen -A \
 && mkdir -p /home/dev/.ssh && chmod 700 /home/dev/.ssh \
 && chown -R dev:dev /home/dev/.ssh
# Fixtures for the file browser (tests/sftp.rs): files owned by other users/groups.
#   a/: folder of dev, .env 640 dev:www (dev is in www) → atomic replace keeps the group
#   b/: folder root:www 755 (not writable), file 664 root:www → rewritten in place
#   c/: folder of dev, file 644 dev:other (not a member) → rewritten in place
RUN addgroup -S www && addgroup -S other && addgroup dev www \
 && mkdir -p /srv/fx/a /srv/fx/b /srv/fx/c \
 && echo "APP_KEY=x" > /srv/fx/a/.env && chown -R dev:dev /srv/fx/a && chgrp www /srv/fx/a/.env && chmod 640 /srv/fx/a/.env \
 && echo "b" > /srv/fx/b/shared.txt && chown root:www /srv/fx/b /srv/fx/b/shared.txt && chmod 755 /srv/fx/b && chmod 664 /srv/fx/b/shared.txt \
 && echo "c" > /srv/fx/c/other.txt && chown -R dev:dev /srv/fx/c && chgrp other /srv/fx/c/other.txt && chmod 644 /srv/fx/c/other.txt
# A dedicated user for the agents (tests/agent.rs): dev may become it with sudo, nothing else.
RUN apk add --no-cache sudo \
 && adduser -D -s /bin/bash agente \
 && echo 'dev ALL=(agente) NOPASSWD: ALL' > /etc/sudoers.d/connector-agente && chmod 440 /etc/sudoers.d/connector-agente \
 && mkdir -p /home/agente/.local/bin && printf '#!/bin/sh\necho "2.1.300 (Claude Code)"\n' > /home/agente/.local/bin/claude && chmod 755 /home/agente/.local/bin/claude \
 && chown -R agente:agente /home/agente
# A fake Laravel app (.env, artisan, migrations) for the Laravel integrations (tests/laravel.rs).
COPY fake-app/ /srv/app/
RUN chown -R dev:dev /srv/app
COPY sshd_config /etc/ssh/sshd_config
# Dev only: fake systemd tools for the server overview, the logs and the service actions.
COPY fake-bin/ /usr/local/bin/
# Service actions (tests/units.rs): sudo for dev WITH its password (devpw), unit files of a
# package (/lib) and of the admin (/etc), state of the fake systemctl.
RUN echo 'dev:devpw' | chpasswd \
 && echo 'dev ALL=(root) ALL' > /etc/sudoers.d/connector-units && chmod 440 /etc/sudoers.d/connector-units \
 && mkdir -p /lib/systemd/system /etc/systemd/system /var/lib/fake-systemd \
 && printf '[Unit]\nDescription=MySQL Community Server\n\n[Service]\nExecStart=/usr/sbin/mysqld\n' > /lib/systemd/system/mysql.service \
 && printf '[Unit]\nDescription=SinLog core MQTT\n\n[Service]\nExecStart=/srv/app/artisan sinlog:mqtt\nRestart=always\n' > /etc/systemd/system/sinlog-core-mqtt.service \
 && sleep 1 && touch /var/lib/fake-systemd/reloaded
# Docker panel (tests/docker.rs): fake docker CLI in fake-bin; dev uses it without sudo, as
# a member of the docker group on a real server.
RUN mkdir -p /var/lib/fake-docker && chown dev:dev /var/lib/fake-docker
EXPOSE 22
CMD ["/usr/sbin/sshd", "-D", "-e"]
