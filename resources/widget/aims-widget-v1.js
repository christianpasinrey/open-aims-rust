/*!
 * AIMS · widget de soporte v1
 *
 * Uso:
 *   <script src="https://TU-AIMS/widget/v1.js" data-key="wk_…" async></script>
 *
 * Atributos opcionales:
 *   data-app-version="2.3.1"   versión de tu app (se adjunta al ticket)
 *   data-identity="…"          identidad firmada por TU servidor (ver docs)
 *   data-label="Soporte"       texto del botón
 *   data-button="false"        no pintar el botón; ábrelo con AimsSupport.open()
 *
 * API:
 *   AimsSupport.open() / .close()
 *   AimsSupport.identify(token)   identidad firmada (recomendado si tus usuarios
 *                                 han iniciado sesión: no tendrán que escribir
 *                                 nombre ni email)
 *
 * Sin dependencias. Todo vive en un Shadow DOM para no chocar con tus estilos.
 * No captura tu página: las capturas las adjunta el usuario (fichero o Ctrl+V).
 */
(function () {
    'use strict';

    var script = document.currentScript;
    if (!script || window.AimsSupport) {
        return;
    }

    var KEY = script.getAttribute('data-key');
    if (!KEY) {
        console.warn('[AIMS] Falta data-key en el script del widget.');
        return;
    }

    var BASE = new URL(script.src).origin;
    var ENDPOINT = BASE + '/widget/v1/' + encodeURIComponent(KEY) + '/tickets';
    var APP_VERSION = script.getAttribute('data-app-version') || '';
    var LABEL = script.getAttribute('data-label') || 'Soporte';
    var SHOW_BUTTON = script.getAttribute('data-button') !== 'false';
    var identity = script.getAttribute('data-identity') || '';
    var MAX_FILES = 3;
    var MAX_BYTES = 5 * 1024 * 1024;
    var TYPES = ['image/png', 'image/jpeg', 'image/webp'];

    var CSS =
        ':host{all:initial}' +
        '*{box-sizing:border-box;font-family:system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}' +
        '.btn{position:fixed;right:20px;bottom:20px;z-index:2147483000;border:0;border-radius:999px;padding:10px 16px;' +
        'background:#c2552d;color:#fff;font-size:14px;font-weight:600;cursor:pointer;box-shadow:0 6px 20px rgba(0,0,0,.18)}' +
        '.btn:focus-visible{outline:3px solid #f0b49c;outline-offset:2px}' +
        '.panel{position:fixed;right:20px;bottom:76px;z-index:2147483001;width:min(380px,calc(100vw - 24px));' +
        'max-height:calc(100vh - 100px);overflow:auto;background:#fff;color:#1f1a17;border:1px solid #e9e2d8;' +
        'border-radius:14px;box-shadow:0 18px 50px rgba(0,0,0,.22);padding:18px}' +
        'h2{margin:0 0 4px;font-size:16px}p{margin:0 0 12px;font-size:13px;color:#6b625b}' +
        'label{display:block;margin:10px 0 4px;font-size:12.5px;font-weight:600}' +
        'input,textarea,select{width:100%;border:1px solid #ddd3c6;border-radius:8px;padding:8px 10px;font-size:14px;color:#1f1a17;background:#fff}' +
        'textarea{min-height:96px;resize:vertical}' +
        'input:focus,textarea:focus,select:focus{outline:2px solid #f0b49c;border-color:#c2552d}' +
        '.kinds{display:flex;gap:6px}.kinds button{flex:1;border:1px solid #ddd3c6;background:#fff;border-radius:8px;padding:7px;font-size:13px;cursor:pointer}' +
        '.kinds button[aria-pressed=true]{background:#c2552d;border-color:#c2552d;color:#fff}' +
        '.files{display:flex;flex-wrap:wrap;gap:6px;margin-top:6px}.chip{display:flex;align-items:center;gap:4px;background:#f6f3ee;border-radius:6px;padding:3px 6px;font-size:12px}' +
        '.chip button{border:0;background:none;cursor:pointer;font-size:14px;line-height:1;color:#6b625b}' +
        '.hint{font-size:12px;color:#8a837d;margin-top:4px}' +
        '.row{display:flex;justify-content:space-between;align-items:center;margin-top:14px;gap:8px}' +
        '.send{border:0;border-radius:8px;padding:9px 14px;background:#c2552d;color:#fff;font-weight:600;font-size:14px;cursor:pointer}' +
        '.send[disabled]{opacity:.6;cursor:default}.ghost{border:0;background:none;color:#6b625b;font-size:13px;cursor:pointer}' +
        '.err{color:#b42318;font-size:12.5px;margin-top:6px}.ok{font-size:14px}' +
        '.hp{position:absolute;left:-10000px;width:1px;height:1px;overflow:hidden}';

    var host = document.createElement('div');
    host.setAttribute('data-aims-support', '');
    var root = host.attachShadow({ mode: 'open' });
    root.innerHTML = '<style>' + CSS + '</style>';

    var state = { open: false, kind: 'incidencia', files: [], sending: false };
    var button, panel;

    function el(tag, attrs, text) {
        var n = document.createElement(tag);
        for (var k in attrs || {}) {
            n.setAttribute(k, attrs[k]);
        }
        if (text != null) {
            n.textContent = text;
        }
        return n;
    }

    function render() {
        if (panel) {
            panel.remove();
        }
        panel = el('div', { class: 'panel', role: 'dialog', 'aria-modal': 'false', 'aria-labelledby': 'aims-t' });
        panel.hidden = !state.open;

        panel.appendChild(el('h2', { id: 'aims-t' }, '¿En qué podemos ayudarte?'));
        panel.appendChild(el('p', {}, 'Tu mensaje llega directamente al equipo que desarrolla esta aplicación.'));

        var form = el('form', { novalidate: '' });

        form.appendChild(el('label', {}, 'Tipo'));
        var kinds = el('div', { class: 'kinds', role: 'group', 'aria-label': 'Tipo de consulta' });
        [['incidencia', 'Algo falla'], ['duda', 'Tengo una duda'], ['mejora', 'Propuesta']].forEach(function (k) {
            var b = el('button', { type: 'button', 'aria-pressed': String(state.kind === k[0]) }, k[1]);
            b.addEventListener('click', function () {
                state.kind = k[0];
                kinds.querySelectorAll('button').forEach(function (x) {
                    x.setAttribute('aria-pressed', String(x === b));
                });
            });
            kinds.appendChild(b);
        });
        form.appendChild(kinds);

        function field(name, label, tag, attrs) {
            form.appendChild(el('label', { for: 'aims-' + name }, label));
            var input = el(tag, Object.assign({ id: 'aims-' + name, name: name }, attrs || {}));
            form.appendChild(input);
            return input;
        }

        field('title', 'Asunto', 'input', { maxlength: '200', required: '' });
        field('description', 'Cuéntanos qué ha pasado', 'textarea', { maxlength: '10000', required: '' });
        if (!identity) {
            field('name', 'Tu nombre', 'input', { maxlength: '120', autocomplete: 'name', required: '' });
            field('email', 'Tu email', 'input', { type: 'email', maxlength: '255', autocomplete: 'email', required: '' });
        }

        form.appendChild(el('label', { for: 'aims-files' }, 'Capturas (opcional)'));
        var fileInput = el('input', { id: 'aims-files', type: 'file', accept: TYPES.join(','), multiple: '' });
        form.appendChild(fileInput);
        form.appendChild(el('div', { class: 'hint' }, 'Hasta 3 imágenes de 5 MB. También puedes pegarlas con Ctrl+V.'));
        var filesBox = el('div', { class: 'files' });
        form.appendChild(filesBox);

        // Honeypot: invisible to people, tempting to bots.
        var hp = el('div', { class: 'hp', 'aria-hidden': 'true' });
        hp.appendChild(el('input', { name: 'website', tabindex: '-1', autocomplete: 'off' }));
        form.appendChild(hp);

        var err = el('div', { class: 'err', role: 'alert' });
        form.appendChild(err);

        var row = el('div', { class: 'row' });
        var cancel = el('button', { type: 'button', class: 'ghost' }, 'Cerrar');
        var send = el('button', { type: 'submit', class: 'send' }, 'Enviar');
        row.appendChild(cancel);
        row.appendChild(send);
        form.appendChild(row);
        panel.appendChild(form);

        function drawFiles() {
            filesBox.textContent = '';
            state.files.forEach(function (f, i) {
                var c = el('span', { class: 'chip' }, f.name || 'captura');
                var x = el('button', { type: 'button', 'aria-label': 'Quitar ' + (f.name || 'captura') }, '×');
                x.addEventListener('click', function () {
                    state.files.splice(i, 1);
                    drawFiles();
                });
                c.appendChild(x);
                filesBox.appendChild(c);
            });
        }

        function addFiles(list) {
            for (var i = 0; i < list.length; i++) {
                var f = list[i];
                if (TYPES.indexOf(f.type) === -1) {
                    err.textContent = 'Solo imágenes PNG, JPEG o WebP.';
                    continue;
                }
                if (f.size > MAX_BYTES) {
                    err.textContent = 'Cada imagen puede ocupar como máximo 5 MB.';
                    continue;
                }
                if (state.files.length >= MAX_FILES) {
                    err.textContent = 'Como máximo 3 capturas.';
                    break;
                }
                state.files.push(f);
            }
            drawFiles();
        }

        fileInput.addEventListener('change', function () {
            err.textContent = '';
            addFiles(fileInput.files);
            fileInput.value = '';
        });
        form.addEventListener('paste', function (e) {
            var items = (e.clipboardData && e.clipboardData.files) || [];
            if (items.length) {
                err.textContent = '';
                addFiles(items);
            }
        });
        cancel.addEventListener('click', close);

        form.addEventListener('submit', function (e) {
            e.preventDefault();
            if (state.sending) {
                return;
            }
            err.textContent = '';

            var fd = new FormData(form);
            fd.delete('files');
            fd.append('kind', state.kind);
            state.files.forEach(function (f) {
                fd.append('screenshots[]', f, f.name || 'captura.png');
            });
            if (identity) {
                fd.append('identity', identity);
            }
            fd.append('page_url', location.href.slice(0, 2048));
            fd.append('user_agent', navigator.userAgent.slice(0, 500));
            fd.append('viewport', window.innerWidth + 'x' + window.innerHeight);
            if (APP_VERSION) {
                fd.append('app_version', APP_VERSION);
            }

            state.sending = true;
            send.disabled = true;
            send.textContent = 'Enviando…';

            fetch(ENDPOINT, { method: 'POST', body: fd, headers: { Accept: 'application/json' }, credentials: 'omit' })
                .then(function (r) {
                    return r.json().catch(function () {
                        return {};
                    }).then(function (body) {
                        return { status: r.status, body: body };
                    });
                })
                .then(function (res) {
                    if (res.status === 201) {
                        state.files = [];
                        panel.textContent = '';
                        panel.appendChild(el('h2', {}, '¡Recibido!'));
                        panel.appendChild(el('p', { class: 'ok' },
                            'Gracias. El equipo ya tiene tu consulta' +
                            (res.body.identifier ? ' (' + res.body.identifier + ')' : '') +
                            ' y te contestaremos lo antes posible.'));
                        var again = el('button', { type: 'button', class: 'send' }, 'Cerrar');
                        again.addEventListener('click', close);
                        panel.appendChild(again);
                        return;
                    }
                    var errors = res.body && res.body.errors;
                    var first = errors && Object.keys(errors).length ? errors[Object.keys(errors)[0]][0] : null;
                    err.textContent = first || res.body.message || 'No se ha podido enviar. Inténtalo de nuevo.';
                })
                .catch(function () {
                    err.textContent = 'No hay conexión con el servicio de soporte. Inténtalo de nuevo.';
                })
                .then(function () {
                    state.sending = false;
                    send.disabled = false;
                    send.textContent = 'Enviar';
                });
        });

        root.appendChild(panel);
    }

    function open() {
        state.open = true;
        render();
        panel.hidden = false;
        var first = panel.querySelector('#aims-title');
        if (first) {
            first.focus();
        }
    }

    function close() {
        state.open = false;
        if (panel) {
            panel.hidden = true;
        }
        if (button) {
            button.focus();
        }
    }

    if (SHOW_BUTTON) {
        button = el('button', { class: 'btn', type: 'button', 'aria-haspopup': 'dialog' }, LABEL);
        button.addEventListener('click', function () {
            state.open ? close() : open();
        });
        root.appendChild(button);
    }

    root.addEventListener('keydown', function (e) {
        if (e.key === 'Escape' && state.open) {
            close();
        }
    });

    window.AimsSupport = {
        open: open,
        close: close,
        identify: function (token) {
            identity = token || '';
            if (state.open) {
                render();
            }
        },
    };

    (document.body || document.documentElement).appendChild(host);
})();
