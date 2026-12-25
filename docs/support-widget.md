# Support widget

A "Soporte" button inside a client's application. What its users send reaches AIMS as an issue of the project, in the triage state ("Por revisar") and with the label **Soporte**, together with the technical details (page, browser, version, screen size) and up to three screenshots.

## Turning it on

In AIMS: **Proyecto → Soporte**.

1. Choose the team that receives the tickets (one of the project's teams).
2. List the domains where it will be installed, one per line: `https://app.client.com`. Only submissions from those origins are accepted.
3. Copy the snippet and the **signing key**. The key is shown only once; if it is lost, generate a new one.

## Installing it in the client's app

Before `</body>`:

```html
<script src="https://YOUR-AIMS/widget/v1.js"
        data-key="wk_…"
        data-app-version="2.3.1" async></script>
```

| Attribute | What it does |
|---|---|
| `data-key` | Required. Identifies the project's widget. |
| `data-app-version` | Version of the app; attached to each ticket. |
| `data-identity` | Signed identity of the user (see below). |
| `data-label` | Text of the button ("Soporte" by default). |
| `data-button="false"` | Does not draw the button; open it with `AimsSupport.open()`. |

API in `window.AimsSupport`: `open()`, `close()`, `identify(token)`.

If the app uses a **Content-Security-Policy**, add the AIMS domain to `script-src` and `connect-src`.

The widget lives in a Shadow DOM: it neither inherits nor changes the app's styles. It never captures the screen on its own; the user attaches the screenshots (file picker or Ctrl+V).

## Signed identity (recommended)

When users are already signed in to the app, its server signs who they are and the widget does not ask for their name or email. Also, **only users with a signed identity** are told by mail when the team answers with a visible comment or resolves the ticket. An email typed into the form never receives automatic mail, so nobody can use the form to send mail to third parties.

The token is `base64url(json) + "." + base64url(HMAC-SHA256(json part, key))`, with these fields:

| Field | |
|---|---|
| `email` | Required. |
| `name` | Optional. |
| `external_id` | Optional: the user's id in the app. |
| `exp` | Required. Expiry in Unix seconds; at most 1 hour ahead (10 minutes recommended). |

**The key must never reach the browser**: always sign on the server.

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

Pass it in `data-identity="…"` or, if it is generated later, with `AimsSupport.identify(identity)`.

A tampered or expired token is rejected (it does not become anonymous): renew it before it expires if the session is long.

## Limits and protection

- 10 submissions every 10 minutes per user (IP) and 300 per hour per widget.
- Screenshots: PNG, JPEG or WebP; up to 3, of 5 MB each. The server encodes them again (which removes metadata such as the location) and keeps them in private storage; only the team and the contacts of the project's client see them.
- Notifications to the team (mail and Telegram) carry only the identifier and the subject of the ticket: no description, emails or screenshots, because the users may be patients.
- The endpoint uses neither session nor cookies.
