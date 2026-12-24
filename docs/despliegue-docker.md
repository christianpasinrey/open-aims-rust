# AIMS en un servidor, con Docker

Cuatro contenedores permanentes: la web, la cola (correos, Telegram, avisos a agentes, GitHub) y el programador de tareas, los tres de la misma imagen, y MySQL 8.4. Un quinto aplica las migraciones y termina antes de que arranquen los demás.

```mermaid
flowchart LR
  P[Proxy con HTTPS] -->|127.0.0.1:8000| W[web]
  W --> D[(MySQL)]
  Q[queue] --> D
  S[scheduler] --> D
  M[migrate, una vez] --> D
  W --- F[(volumen storage)]
  Q --- F
```

## Antes de empezar

- Docker con `docker compose` 2.24 o posterior.
- Un proxy con HTTPS delante. La web solo escucha en `127.0.0.1`: sin proxy no se llega a ella desde fuera.
- Si la imagen se compila en el propio servidor, 8 GB libres de disco y 4 GB de memoria: con eso y `BUILD_JOBS=2` tardó 10 minutos en la prueba. Con menos memoria es mejor compilarla en otra máquina (abajo).
- Ya en marcha y sin carga, todo junto ocupa unos 700 MB de memoria, casi todos de MySQL.

## Primera vez

```sh
cp .env.docker.example .env.docker && chmod 600 .env.docker
docker compose --env-file .env.docker build migrate
docker run --rm open-aims-rust:latest open-aims-rust key:generate --show
```

En `.env.docker` se rellenan `APP_URL` (la dirección pública, con `https://`), `APP_KEY` (lo que ha escrito la última orden) y `DB_PASSWORD` (letras y números). Lo demás puede esperar.

```sh
docker compose --env-file .env.docker up -d
docker compose --env-file .env.docker ps
```

`web` y `db` deben salir como `healthy` y `migrate` haber terminado con `0`. La primera cuenta se crea a mano, y pide la contraseña:

```sh
docker compose --env-file .env.docker exec web open-aims-rust user:create
```

### El proxy

Tiene que enviar todo el dominio a `http://127.0.0.1:8000`, con `Host`, `X-Forwarded-For` y `X-Forwarded-Proto`, y admitir subidas de 200 MB. En nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:8000;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_set_header X-Forwarded-Proto $scheme;
    client_max_body_size 210m;
    proxy_read_timeout 60s;
}
```

`X-Forwarded-For` lleva `$remote_addr`, no lo que diga el visitante: los límites por dirección dependen de ello.

## Compilar la imagen en otra máquina

```sh
docker compose --env-file .env.docker build migrate
docker save open-aims-rust:latest | gzip > open-aims-rust.tar.gz
# en el servidor
gunzip -c open-aims-rust.tar.gz | docker load
```

Las dos máquinas deben tener el mismo tipo de procesador. En el servidor bastan `compose.yml` y `.env.docker`.

## Actualizar y volver atrás

Se cambia `APP_VERSION` en `.env.docker` por un nombre nuevo, por ejemplo la fecha. Así la imagen anterior sigue ahí.

```sh
docker compose --env-file .env.docker build migrate
docker compose --env-file .env.docker up -d
```

Se hace antes una copia de la base de datos. Para volver atrás se pone el `APP_VERSION` anterior y se repite `up -d`. Si la versión nueva trajo migraciones, la base de datos se restaura también desde la copia.

## Copias de seguridad

Hacen falta tres cosas: la base de datos, el volumen `storage` (archivos subidos y clave de GitHub) y `.env.docker`. Sin su `APP_KEY`, los secretos guardados en la base de datos no se pueden leer.

```sh
docker compose --env-file .env.docker exec -T db sh -c \
  'MYSQL_PWD="$MYSQL_PASSWORD" mysqldump -u aims --single-transaction --no-tablespaces open_aims_rust' | gzip > aims.sql.gz
docker compose --env-file .env.docker exec -T web tar cz -C /app storage > storage.tar.gz
```

Para restaurar, con la web, la cola y el programador parados:

```sh
docker compose --env-file .env.docker stop web queue scheduler
gunzip -c aims.sql.gz | docker compose --env-file .env.docker exec -T db sh -c \
  'MYSQL_PWD="$MYSQL_PASSWORD" mysql -u aims open_aims_rust'
docker compose --env-file .env.docker run --rm --no-deps -T web tar xz -C /app < storage.tar.gz
docker compose --env-file .env.docker up -d
```

`docker compose down` conserva los datos; `down -v` los borra.

## Lo opcional

- **Correo:** `MAIL_MAILER=resend`, `RESEND_API_KEY` y un remitente de un dominio verificado en Resend. Sin esto no sale ninguna invitación.
- **GitHub App** (pull requests y mapa de cambios): los valores `GITHUB_APP_*`, y la clave privada en el volumen:

  ```sh
  docker compose --env-file .env.docker exec -T web sh -c 'umask 077; cat > storage/keys/github-app.pem' < github-app.pem
  docker compose --env-file .env.docker up -d
  docker compose --env-file .env.docker exec web open-aims-rust changes:backfill
  ```

  La última orden trae los pull requests de los últimos 30 días (`--days=90` para más) para que el mapa no empiece vacío.
- **Telegram:** `TELEGRAM_BOT_TOKEN`.

Después de cambiar `.env.docker` hay que repetir `up -d`.

## Traer los datos del AIMS anterior

El orden del día, las comprobaciones y la vuelta atrás están en [cutover.md](cutover.md). Aquí, solo cómo se hace la copia con Docker. Se ensaya antes: se puede repetir las veces que haga falta, y **borra lo que haya en el AIMS nuevo**.

En el servidor del AIMS anterior (ajusta usuario, base de datos y carpeta). `--skip-tz-utc` es imprescindible: sin él, las fechas pueden quedar desplazadas.

```sh
mysqldump --single-transaction --no-tablespaces --set-gtid-purged=OFF --skip-tz-utc -u USUARIO -p BASE | gzip > php.sql.gz
tar czf public.tar.gz -C storage/app/public .
```

En el nuevo, con esos dos archivos, `tools/copy-data.sh` y `tools/reference/audit-cross-workspace.sql` del repositorio:

```sh
docker compose --env-file .env.docker stop web queue scheduler
docker compose --env-file .env.docker cp tools/copy-data.sh db:/tmp/copy-data.sh
docker compose --env-file .env.docker cp tools/reference/audit-cross-workspace.sql db:/tmp/audit.sql

docker compose --env-file .env.docker exec -T db sh -c \
  'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -e "DROP DATABASE IF EXISTS aims_php; CREATE DATABASE aims_php"'
gunzip -c php.sql.gz | docker compose --env-file .env.docker exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql aims_php'
docker compose --env-file .env.docker exec -T db sh -c \
  'DB_PASSWORD="$MYSQL_ROOT_PASSWORD" bash /tmp/copy-data.sh aims_php open_aims_rust'
docker compose --env-file .env.docker run --rm migrate
docker compose --env-file .env.docker exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -t open_aims_rust < /tmp/audit.sql'

docker compose --env-file .env.docker run --rm --no-deps -T web tar xz -C /app/storage/app/private < public.tar.gz
docker compose --env-file .env.docker up -d
```

`migrate` tiene que aplicar tres migraciones: adaptan los archivos, los colores y los nombres de estado que vienen de PHP. En la auditoría, las columnas de filas cruzadas y huérfanas deben ser 0. Al acabar, `aims_php` se puede borrar.

## Cuando algo falla

| Se ve | Mirar |
| --- | --- |
| `migrate` termina con error y nada más arranca | `docker compose --env-file .env.docker logs migrate` |
| Todas las páginas dan 400 | `APP_URL` no es el dominio por el que se entra, o el proxy no manda `Host` |
| No llegan correos | `logs queue`; con `MAIL_MAILER=log` solo se escriben ahí |
| No se puede iniciar sesión, sin error | Falta HTTPS o `X-Forwarded-Proto`: las cookies solo viajan cifradas |
| Alguien ha perdido el acceso | `exec web open-aims-rust user:password <correo>` |
