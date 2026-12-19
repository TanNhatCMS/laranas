import { afterEach, describe, expect, test, vi } from 'vite-plus/test';
import {
    apiPost,
    apiUpload,
    containsWithoutDiacritics,
    convertBytes,
    removeDiacritics,
    PAGE_EXPIRED_MESSAGE,
    type ApiEnvelope,
} from '@/lib/api';

// Node không có `document`: stub tối thiểu đủ cho `document.cookie`.
function setCookie(cookie: string) {
    (globalThis as unknown as { document: { cookie: string } }).document = { cookie };
}

const realFetch = globalThis.fetch;

afterEach(() => {
    globalThis.fetch = realFetch;
    delete (globalThis as unknown as { document?: unknown }).document;
});

type MockResponse = {
    ok: boolean;
    status: number;
    headers?: Headers;
    json: () => Promise<unknown>;
};

function mockFetchResponse(response: MockResponse) {
    const fetchMock = vi.fn(async () => response);
    globalThis.fetch = fetchMock as unknown as typeof fetch;
    return fetchMock;
}

function mockFetch(payload: unknown, ok = true, status = 200) {
    return mockFetchResponse({ ok, status, json: async () => payload });
}

function mockFetch403(headers: Record<string, string>, payload: unknown) {
    return mockFetchResponse({
        ok: false,
        status: 403,
        headers: new Headers(headers),
        json: async () => payload,
    });
}

function mockFetchJsonThrows(ok: boolean, status: number) {
    return mockFetchResponse({
        ok,
        status,
        json: async () => {
            throw new Error('bad json');
        },
    });
}

function mockFetchRejects(error: Error) {
    const fetchMock = vi.fn(async () => {
        throw error;
    });
    globalThis.fetch = fetchMock as unknown as typeof fetch;
    return fetchMock;
}

function lastInit(fetchMock: ReturnType<typeof mockFetch>) {
    const calls = fetchMock.mock.calls as unknown as [string, RequestInit][];
    const [url, init] = calls[0];
    const headers = init.headers as Record<string, string>;
    return { url, init, headers };
}

async function rejectsWithMessage(promise: Promise<unknown>, message: string): Promise<void> {
    try {
        await promise;
    } catch (error) {
        expect((error as Error).message).toBe(message);
        return;
    }
    throw new Error(`expected promise to reject with "${message}"`);
}

async function rejectsWithErrorType(
    promise: Promise<unknown>,
    errorType: new (...args: never[]) => Error,
): Promise<void> {
    try {
        await promise;
    } catch (error) {
        expect(error).toBeInstanceOf(errorType);
        return;
    }
    throw new Error('expected promise to reject');
}

describe('convertBytes', () => {
    test('0 -> "0 Bytes"', () => {
        expect(convertBytes(0)).toBe('0 Bytes');
    });
    test('1 -> "1 Bytes"', () => {
        expect(convertBytes(1)).toBe('1 Bytes');
    });
    test('1023 -> "1023 Bytes"', () => {
        expect(convertBytes(1023)).toBe('1023 Bytes');
    });
    test('1024 -> "1.00 KB"', () => {
        expect(convertBytes(1024)).toBe('1.00 KB');
    });
    test('1536 -> "1.50 KB"', () => {
        expect(convertBytes(1536)).toBe('1.50 KB');
    });
    test('1048575 -> "1024.00 KB" (sát biên MB, toFixed làm tròn lên)', () => {
        expect(convertBytes(1048575)).toBe('1024.00 KB');
    });
    test('1048576 -> "1.00 MB"', () => {
        expect(convertBytes(1048576)).toBe('1.00 MB');
    });
    test('1572864 -> "1.50 MB"', () => {
        expect(convertBytes(1572864)).toBe('1.50 MB');
    });
    test('1073741823 -> "1024.00 MB" (sát biên GB, toFixed làm tròn lên)', () => {
        expect(convertBytes(1073741823)).toBe('1024.00 MB');
    });
    test('1073741824 -> "1.00 GB"', () => {
        expect(convertBytes(1073741824)).toBe('1.00 GB');
    });
    test('3221225472 -> "3.00 GB"', () => {
        expect(convertBytes(3221225472)).toBe('3.00 GB');
    });
    test('-5 -> "-5 Bytes" (số âm rơi vào nhánh đầu)', () => {
        expect(convertBytes(-5)).toBe('-5 Bytes');
    });
});

describe('removeDiacritics', () => {
    test('"Nguyễn Tuấn Kiệt" -> "Nguyen Tuan Kiet"', () => {
        expect(removeDiacritics('Nguyễn Tuấn Kiệt')).toBe('Nguyen Tuan Kiet');
    });
    test('"Hà Nội" -> "Ha Noi"', () => {
        expect(removeDiacritics('Hà Nội')).toBe('Ha Noi');
    });
    test('"Cà phê sữa đá" -> "Ca phe sua đa"', () => {
        expect(removeDiacritics('Cà phê sữa đá')).toBe('Ca phe sua đa');
    });
    test('"Đà Nẵng" -> "Đa Nang" (Đ giữ nguyên, không strip)', () => {
        expect(removeDiacritics('Đà Nẵng')).toBe('Đa Nang');
    });
    test('"ÀÉÎÕŨ" -> "AEIOU" (chữ hoa có dấu)', () => {
        expect(removeDiacritics('ÀÉÎÕŨ')).toBe('AEIOU');
    });
    test('"" -> ""', () => {
        expect(removeDiacritics('')).toBe('');
    });
    test('"abc 123 !@#" giữ nguyên', () => {
        expect(removeDiacritics('abc 123 !@#')).toBe('abc 123 !@#');
    });
    test('"không dấu" -> "khong dau"', () => {
        expect(removeDiacritics('không dấu')).toBe('khong dau');
    });
});

describe('containsWithoutDiacritics', () => {
    test('("Nguyễn Tuấn Kiệt", "tuan") -> true', () => {
        expect(containsWithoutDiacritics('Nguyễn Tuấn Kiệt', 'tuan')).toBe(true);
    });
    test('("Nguyễn", "NGUYEN") -> true (không phân biệt hoa/thường)', () => {
        expect(containsWithoutDiacritics('Nguyễn', 'NGUYEN')).toBe(true);
    });
    test('("Hà Nội", "noi") -> true', () => {
        expect(containsWithoutDiacritics('Hà Nội', 'noi')).toBe(true);
    });
    test('("Hà Nội", "xyz") -> false', () => {
        expect(containsWithoutDiacritics('Hà Nội', 'xyz')).toBe(false);
    });
    test('("abc", "") -> true (includes("") luôn true)', () => {
        expect(containsWithoutDiacritics('abc', '')).toBe(true);
    });
    test('("Đà Nẵng", "da") -> false (Đ không strip)', () => {
        expect(containsWithoutDiacritics('Đà Nẵng', 'da')).toBe(false);
    });
    test('("Đà Nẵng", "đa") -> true (đối chứng: tìm đúng "đa" thì khớp)', () => {
        expect(containsWithoutDiacritics('Đà Nẵng', 'đa')).toBe(true);
    });
    test('("abc", "ABCD") -> false', () => {
        expect(containsWithoutDiacritics('abc', 'ABCD')).toBe(false);
    });
});

describe('xsrfToken (gián tiếp qua apiPost)', () => {
    test('cookie "" -> header ""', async () => {
        setCookie('');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('');
    });
    test('cookie "foo=bar" -> header "" (không có XSRF-TOKEN)', async () => {
        setCookie('foo=bar');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('');
    });
    test('cookie đầu chuỗi -> "abc123"', async () => {
        setCookie('XSRF-TOKEN=abc123; foo=bar');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('abc123');
    });
    test('cookie giữa chuỗi -> "abc123"', async () => {
        setCookie('foo=bar; XSRF-TOKEN=abc123; baz=qux');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('abc123');
    });
    test('cookie cuối chuỗi -> "abc123"', async () => {
        setCookie('foo=bar; XSRF-TOKEN=abc123');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('abc123');
    });
    test('"%3D" -> "=", "%2F" -> "/" (case cốt lõi: URL-decode)', async () => {
        setCookie('XSRF-TOKEN=abc%3Ddef%2Fghi');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('abc=def/ghi');
    });
    test('token base64 có %3D ở cuối -> "="', async () => {
        setCookie('XSRF-TOKEN=eyJpdiI6IjEyMyJ9%3D');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('eyJpdiI6IjEyMyJ9=');
    });
    test('"XSRF-TOKEN2=wrong; XSRF-TOKEN=right" -> "right"', async () => {
        setCookie('XSRF-TOKEN2=wrong; XSRF-TOKEN=right');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('right');
    });
    test('"XSRF-TOKEN=" -> header "" (giá trị rỗng)', async () => {
        setCookie('XSRF-TOKEN=');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('');
    });
    test('thiếu space sau ";" -> header "" (regex đòi "; ")', async () => {
        setCookie('foo=bar;XSRF-TOKEN=abc');
        const fetchMock = mockFetch({ success: true });
        await apiPost('/api/v1/auth/login', {});
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('');
    });
    test('chuỗi % không hợp lệ -> apiPost reject URIError', async () => {
        setCookie('XSRF-TOKEN=%E0%A4%A');
        mockFetch({ success: true });
        await rejectsWithErrorType(apiPost('/api/v1/auth/login', {}), URIError);
    });
});

describe('apiPost — request shape', () => {
    test('login: đúng url, method POST, credentials, headers, body JSON', async () => {
        setCookie('XSRF-TOKEN=abc%3Ddef%2Fghi');
        const fetchMock = mockFetch({ success: true, data: {} });
        await apiPost('/api/v1/auth/login', { username: 'a', password: 'b' });
        expect(fetchMock).toHaveBeenCalledTimes(1);
        const { url, init, headers } = lastInit(fetchMock);
        expect(url).toBe('/api/v1/auth/login');
        expect(init.method).toBe('POST');
        expect(init.credentials).toBe('same-origin');
        expect(headers['Content-Type']).toBe('application/json');
        expect(headers['Accept']).toBe('application/json');
        expect(headers['X-XSRF-TOKEN']).toBe('abc=def/ghi');
        expect(init.body).toBe(JSON.stringify({ username: 'a', password: 'b' }));
    });
    test('path khác: body { id: 1 } (không hard-code path)', async () => {
        setCookie('XSRF-TOKEN=abc123');
        const fetchMock = mockFetch({ success: true, data: {} });
        await apiPost('/api/v1/folders', { id: 1 });
        const { url, init } = lastInit(fetchMock);
        expect(url).toBe('/api/v1/folders');
        expect(init.body).toBe(JSON.stringify({ id: 1 }));
    });
    test('không truyền body -> body "{}" (default param)', async () => {
        setCookie('XSRF-TOKEN=abc123');
        const fetchMock = mockFetch({ success: true, data: {} });
        await apiPost('/api/v1/auth/my-folder');
        expect(lastInit(fetchMock).init.body).toBe('{}');
    });
    test('cookie rỗng -> vẫn gửi header X-XSRF-TOKEN ""', async () => {
        setCookie('');
        const fetchMock = mockFetch({ success: true, data: {} });
        await apiPost('/api/v1/auth/login', { username: 'a' });
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('');
    });
});

describe('apiPost — response / envelope / lỗi', () => {
    test('HTTP 200 success -> resolve đúng envelope', async () => {
        setCookie('');
        mockFetch({ success: true, data: { id: 1 } });
        expect(await apiPost('/api/v1/folders', {})).toEqual({ success: true, data: { id: 1 } });
    });
    test('HTTP 200 success=false -> resolve, không throw', async () => {
        setCookie('');
        mockFetch({ success: false, message: 'Sai mật khẩu' });
        expect(await apiPost('/api/v1/auth/login', {})).toEqual({ success: false, message: 'Sai mật khẩu' });
    });
    test('HTTP 400 có message -> resolve, không throw', async () => {
        setCookie('');
        mockFetch({ success: false, message: 'Dữ liệu không hợp lệ' }, false, 400);
        expect(await apiPost('/api/v1/folders', {})).toEqual({ success: false, message: 'Dữ liệu không hợp lệ' });
    });
    test('HTTP 403 + x-csrf-error: token-mismatch -> reject PAGE_EXPIRED_MESSAGE', async () => {
        setCookie('');
        mockFetch403({ 'x-csrf-error': 'token-mismatch' }, { success: false, message: 'Forbidden' });
        await rejectsWithMessage(apiPost('/api/v1/folders', {}), PAGE_EXPIRED_MESSAGE);
    });
    test('HTTP 403 thường (không header) -> giữ đường authorization-denied', async () => {
        setCookie('');
        mockFetch403({}, { success: false, message: 'Bạn không có quyền' });
        expect(await apiPost('/api/v1/folders', {})).toEqual({ success: false, message: 'Bạn không có quyền' });
    });
    test('HTTP 403 thường không message -> reject Error("HTTP 403")', async () => {
        setCookie('');
        mockFetch403({}, {});
        await rejectsWithMessage(apiPost('/api/v1/folders', {}), 'HTTP 403');
    });
    test('HTTP 403 + x-csrf-error giá trị khác -> giữ đường authorization-denied', async () => {
        setCookie('');
        mockFetch403({ 'x-csrf-error': 'other' }, { success: false, message: 'Bạn không có quyền' });
        expect(await apiPost('/api/v1/folders', {})).toEqual({ success: false, message: 'Bạn không có quyền' });
    });
    test('HTTP 403 + x-csrf-error giá trị khác, không message -> reject Error("HTTP 403")', async () => {
        setCookie('');
        mockFetch403({ 'x-csrf-error': 'other' }, {});
        await rejectsWithMessage(apiPost('/api/v1/folders', {}), 'HTTP 403');
    });
    test('HTTP 500 không message -> reject Error("HTTP 500")', async () => {
        setCookie('');
        mockFetch({}, false, 500);
        await rejectsWithMessage(apiPost('/api/v1/folders', {}), 'HTTP 500');
    });
    test('HTTP 200 json lỗi -> resolve {} (lỗi json được nuốt)', async () => {
        setCookie('');
        mockFetchJsonThrows(true, 200);
        expect(await apiPost('/api/v1/folders', {})).toEqual({} as unknown as ApiEnvelope);
    });
    test('HTTP 400 json lỗi -> reject Error("HTTP 400")', async () => {
        setCookie('');
        mockFetchJsonThrows(false, 400);
        await rejectsWithMessage(apiPost('/api/v1/folders', {}), 'HTTP 400');
    });
    test('fetch reject -> lan truyền đúng lỗi, không bọc lại', async () => {
        setCookie('');
        mockFetchRejects(new Error('Network down'));
        await rejectsWithMessage(apiPost('/api/v1/folders', {}), 'Network down');
    });
    test('JWT fields passthrough nguyên vẹn', async () => {
        setCookie('');
        mockFetch({ success: true, access_token: 'tok', token_type: 'bearer', expires_in: 8640000 });
        expect(await apiPost('/api/v1/auth/login', {})).toEqual({
            success: true,
            access_token: 'tok',
            token_type: 'bearer',
            expires_in: 8640000,
        });
    });
});

describe('apiUpload', () => {
    test('không header Content-Type, body là đúng FormData truyền vào', async () => {
        setCookie('XSRF-TOKEN=abc123');
        const form = new FormData();
        form.append('folder_id', '3');
        const fetchMock = mockFetch({ success: true });
        await apiUpload('/api/v1/file/upload', form);
        const { url, init, headers } = lastInit(fetchMock);
        expect(url).toBe('/api/v1/file/upload');
        expect(init.method).toBe('POST');
        expect(init.credentials).toBe('same-origin');
        expect('Content-Type' in headers).toBe(false);
        expect(headers['Accept']).toBe('application/json');
        expect(headers['X-XSRF-TOKEN']).toBe('abc123');
        expect(init.body).toBe(form);
    });
    test('XSRF decode: cookie %3D/%2F -> header đã decode', async () => {
        setCookie('XSRF-TOKEN=abc%3Ddef%2Fghi');
        const form = new FormData();
        const fetchMock = mockFetch({ success: true });
        await apiUpload('/api/v1/file/upload', form);
        expect(lastInit(fetchMock).headers['X-XSRF-TOKEN']).toBe('abc=def/ghi');
    });
    test('HTTP 200 success -> resolve envelope', async () => {
        setCookie('');
        mockFetch({ success: true });
        expect(await apiUpload('/api/v1/file/upload', new FormData())).toEqual({ success: true });
    });
    test('HTTP 400 có message -> resolve, không throw', async () => {
        setCookie('');
        mockFetch({ success: false, message: 'File quá lớn' }, false, 400);
        expect(await apiUpload('/api/v1/file/upload', new FormData())).toEqual({
            success: false,
            message: 'File quá lớn',
        });
    });
    test('HTTP 413 không message -> reject Error("HTTP 413")', async () => {
        setCookie('');
        mockFetch({}, false, 413);
        await rejectsWithMessage(apiUpload('/api/v1/file/upload', new FormData()), 'HTTP 413');
    });
    test('HTTP 200 json lỗi -> resolve {}', async () => {
        setCookie('');
        mockFetchJsonThrows(true, 200);
        expect(await apiUpload('/api/v1/file/upload', new FormData())).toEqual({} as unknown as ApiEnvelope);
    });
    test('HTTP 500 json lỗi -> reject Error("HTTP 500")', async () => {
        setCookie('');
        mockFetchJsonThrows(false, 500);
        await rejectsWithMessage(apiUpload('/api/v1/file/upload', new FormData()), 'HTTP 500');
    });
    test('fetch reject -> lan truyền đúng lỗi', async () => {
        setCookie('');
        mockFetchRejects(new Error('Network down'));
        await rejectsWithMessage(apiUpload('/api/v1/file/upload', new FormData()), 'Network down');
    });
});
