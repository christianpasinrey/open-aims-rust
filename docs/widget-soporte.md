# Widget de soporte

Un botón «Soporte» dentro de la aplicación de un cliente. Lo que envían sus usuarios llega a AIMS como una tarea del proyecto, en «Por revisar» y con la etiqueta **Soporte**, junto con los datos técnicos (página, navegador, versión, tamaño de pantalla) y hasta tres capturas.

## Activarlo

En AIMS: **Proyecto → Soporte**.

1. Elige el equipo que recibe los tickets (uno de los equipos del proyecto).
2. Indica los dominios donde se instalará, uno por línea: `https://app.cliente.com`. Solo se aceptan envíos desde esos orígenes.
3. Copia el fragmento y la **clave de firma**. La clave solo se muestra una vez; si se pierde, genera una nueva.

## Instalarlo en la app del cliente

Antes de `</body>`:

```html
<script src="https://TU-AIMS/widget/v1.js"
        data-key="wk_…"
        data-app-version="2.3.1" async></script>
```

| Atributo | Para qué |
|---|---|
| `data-key` | Obligatorio. Identifica el widget del proyecto. |
| `data-app-version` | Versión de la app; se adjunta a cada ticket. |
| `data-identity` | Identidad firmada del usuario (ver abajo). |
| `data-label` | Texto del botón (por defecto «Soporte»). |
| `data-button="false"` | No pinta el botón; ábrelo con `AimsSupport.open()`. |

API en `window.AimsSupport`: `open()`, `close()`, `identify(token)`.

Si la app usa **Content-Security-Policy**, añade el dominio de AIMS a `script-src` y `connect-src`.

El widget vive en un Shadow DOM: no hereda ni altera los estilos de la app. No captura la pantalla por su cuenta; las capturas las adjunta el usuario (selector de archivo o Ctrl+V).

## Identidad firmada (recomendado)

Si los usuarios ya han iniciado sesión en la app, su servidor firma quiénes son y el widget no les pide nombre ni email. Además, **solo a los usuarios con identidad firmada** les avisamos por correo cuando el equipo responde con un comentario visible o resuelve el ticket. Un email escrito a mano en el formulario nunca recibe correos automáticos, para que nadie pueda usar el formulario para enviar correo a terceros.

El token es `base64url(json) + "." + base64url(HMAC-SHA256(parte json, clave))`, con estos campos:

| Campo | |
|---|---|
| `email` | Obligatorio. |
| `name` | Opcional. |
| `external_id` | Opcional: el id del usuario en la app. |
| `exp` | Obligatorio. Caducidad en segundos Unix; como máximo 1 hora en el futuro (recomendado: 10 minutos). |

**La clave nunca debe llegar al navegador**: firma siempre en el servidor.

PHP:

```php
$b64 = fn (string $s) => rtrim(strtr(base64_encode($s), '+/', '-_'), '=');
$payload = $b64(json_encode([
    'email' => $user->email,
    'name' => $user->name,
    'external_id' => (string) $user->id,
    'exp' => time() + 600,
]));
$identity = $payload.'.'.$b64(hash_hmac('sha256', $payload, env('AIMS_WIDGET_SECRET'), true));
```

Node:

```js
import crypto from 'node:crypto';
const b64 = (b) => Buffer.from(b).toString('base64url');
const payload = b64(JSON.stringify({ email, name, external_id: String(id), exp: Math.floor(Date.now() / 1000) + 600 }));
const identity = `${payload}.${crypto.createHmac('sha256', process.env.AIMS_WIDGET_SECRET).update(payload).digest('base64url')}`;
```

Pásalo en `data-identity="…"` o, si se genera más tarde, con `AimsSupport.identify(identity)`.

Un token manipulado o caducado se rechaza (no se convierte en anónimo): renueva el token antes de que caduque si la sesión es larga.

## Límites y protección

- 10 envíos cada 10 minutos por usuario (IP) y 300 por hora por widget.
- Capturas: PNG, JPEG o WebP; hasta 3 de 5 MB. Se vuelven a codificar en el servidor (se eliminan metadatos como la ubicación) y se guardan en almacenamiento privado; solo las ven el equipo y los contactos del cliente del proyecto.
- Las notificaciones al equipo (correo y Telegram) solo llevan el identificador y el asunto del ticket: ni descripción, ni emails, ni capturas, porque los usuarios pueden ser pacientes.
- El endpoint no usa sesión ni cookies.
