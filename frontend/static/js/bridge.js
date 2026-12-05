'use strict';

/*
 * Tauri 适配层：保留原项目的 fetch('/api/...') 写法，
 * 在桌面/移动 WebView 中把请求转发给 Rust 的 `api` command。
 * 浏览器直接打开 frontend/index.html 时仍走原生 fetch，便于调试。
 */
(function () {
    const inv = (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke) ||
        (window.__TAURI__ && window.__TAURI__.invoke);
    if (!inv) return;

    const nativeFetch = window.fetch.bind(window);

    function decodeBase64(b64) {
        const bin = atob(b64 || '');
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        return bytes;
    }

    function toResponse(result) {
        const body = result && result.body !== undefined ? result.body : null;
        const binary = body && typeof body === 'object' && body.__base64__ !== undefined;
        return {
            ok: !!(result && result.ok),
            status: (result && result.status) || 200,
            json: async () => (binary ? null : body),
            text: async () => (binary ? body.__base64__ : JSON.stringify(body ?? '')),
            arrayBuffer: async () => (binary ? decodeBase64(body.__base64__).buffer : new ArrayBuffer(0)),
            blob: async () => new Blob([binary ? decodeBase64(body.__base64__) : new Uint8Array()])
        };
    }

    window.fetch = async function (input, init = {}) {
        const url = typeof input === 'string' ? input : (input && input.url) || '';

        if (url.indexOf('/api/') === 0) {
            const method = String(init.method || 'GET').toUpperCase();
            let body = null;
            if (init.body !== undefined && init.body !== null) {
                if (typeof init.body === 'string') {
                    try { body = JSON.parse(init.body); } catch (_) { body = init.body; }
                } else {
                    body = init.body;
                }
            }
            try {
                const result = await inv('api', { method, path: url, body });
                return toResponse(result);
            } catch (e) {
                return {
                    ok: false,
                    status: 500,
                    json: async () => ({ ok: false, error: String(e && e.message || e) }),
                    text: async () => String(e && e.message || e),
                    blob: async () => new Blob()
                };
            }
        }

        if (url.indexOf('/static/') === 0) return nativeFetch(url.replace(/^\/static/, './static'), init);
        if (url.indexOf('/templates/') === 0) return nativeFetch(url.replace(/^\/templates/, './templates'), init);
        return nativeFetch(input, init);
    };
})();
