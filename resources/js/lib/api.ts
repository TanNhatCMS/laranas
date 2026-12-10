// Go fetch thay cho axios cua Angular: session cookie + CSRF token
// (middleware web dat cookie `XSRF-TOKEN`; Inertia router tu gui kem,
// nhung fetch thu cong phai tu them header).
export interface ApiEnvelope<T = unknown> {
    success: boolean;
    message?: string;
    data?: T;
    // JWT (login/register/refresh tra them; FE giu session, khong doc /
    // khong luu token — xem `.bangiao/thay-doi-jwt.md` §3.6).
    access_token?: string;
    token_type?: string;
    expires_in?: number;
}

export function xsrfToken(): string {
    const match = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/);
    return match ? decodeURIComponent(match[1]) : '';
}

export async function apiPost<T = unknown>(path: string, body: Record<string, unknown> = {}): Promise<ApiEnvelope<T>> {
    const res = await fetch(path, {
        method: 'POST',
        credentials: 'same-origin',
        headers: {
            'Content-Type': 'application/json',
            Accept: 'application/json',
            'X-XSRF-TOKEN': xsrfToken(),
        },
        body: JSON.stringify(body),
    });
    const json = (await res.json().catch(() => ({}))) as ApiEnvelope<T>;
    if (!res.ok && !json.message) {
        throw new Error(`HTTP ${res.status}`);
    }
    return json;
}

export async function apiGet<T = unknown>(
    path: string,
    params: Record<string, string | number | undefined> = {},
): Promise<ApiEnvelope<T>> {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(params)) {
        if (value !== undefined && value !== '') query.set(key, String(value));
    }
    const qs = query.toString();
    const res = await fetch(qs ? `${path}?${qs}` : path, {
        method: 'GET',
        credentials: 'same-origin',
        headers: { Accept: 'application/json' },
    });
    const json = (await res.json().catch(() => ({}))) as ApiEnvelope<T>;
    if (!res.ok && !json.message) {
        throw new Error(`HTTP ${res.status}`);
    }
    return json;
}

export async function apiUpload<T = unknown>(path: string, form: FormData): Promise<ApiEnvelope<T>> {
    const res = await fetch(path, {
        method: 'POST',
        credentials: 'same-origin',
        headers: {
            Accept: 'application/json',
            'X-XSRF-TOKEN': xsrfToken(),
        },
        body: form,
    });
    const json = (await res.json().catch(() => ({}))) as ApiEnvelope<T>;
    if (!res.ok && !json.message) {
        throw new Error(`HTTP ${res.status}`);
    }
    return json;
}

export function convertBytes(bytes: number): string {
    if (bytes < 1024) return bytes + ' Bytes';
    if (bytes < 1048576) return (bytes / 1024).toFixed(2) + ' KB';
    if (bytes < 1073741824) return (bytes / 1048576).toFixed(2) + ' MB';
    return (bytes / 1073741824).toFixed(2) + ' GB';
}

export function removeDiacritics(str: string): string {
    return str.normalize('NFD').replace(/[̀-ͯ]/g, '');
}

export function containsWithoutDiacritics(string: string, substring: string): boolean {
    return removeDiacritics(string).toLowerCase().includes(removeDiacritics(substring).toLowerCase());
}
