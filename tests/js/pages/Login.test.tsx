// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import { THEME_KEY } from '@/lib/useTheme';
import Login from '@/pages/Login';

const visitMock = vi.fn();

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    router: { visit: (...args: unknown[]) => visitMock(...args) },
}));

let fetchMock: ReturnType<typeof vi.fn>;

function mockJsonResponse(body: Record<string, unknown>, ok = true, status = 200) {
    return {
        ok,
        status,
        headers: new Headers(),
        json: async () => body,
    } as Response;
}

beforeEach(() => {
    localStorage.clear();
    delete document.documentElement.dataset.theme;
    visitMock.mockReset();
    fetchMock = vi.fn(async () => mockJsonResponse({ success: true, data: { user: { username: 'alice' } } }));
    vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
    cleanup();
    localStorage.clear();
    delete document.documentElement.dataset.theme;
    vi.unstubAllGlobals();
});

describe('Login page', () => {
    it('renders heading, theme toggle, remember switch, and credential inputs', () => {
        render(<Login />);

        expect(screen.getByRole('heading', { name: 'Đăng nhập' })).toBeTruthy();
        expect(screen.getByText('LaraNAS')).toBeTruthy();

        const themeToggle = screen.getByRole('button', { name: 'Giao diện tối' });
        expect(themeToggle.getAttribute('aria-pressed')).toBe('false');

        const rememberSwitch = screen.getByRole('switch', { name: 'Ghi nhớ trên trình duyệt này' }) as HTMLInputElement;
        expect(rememberSwitch.checked).toBe(false);

        expect(screen.getByLabelText('Tên đăng nhập')).toBeTruthy();
        expect(screen.getByLabelText('Mật khẩu')).toBeTruthy();
        expect(screen.getByRole('button', { name: 'Đăng nhập' })).toBeTruthy();
    });

    it('toggles between light and dark theme and persists to localStorage', () => {
        render(<Login />);

        const themeToggle = screen.getByRole('button', { name: 'Giao diện tối' });
        fireEvent.click(themeToggle);

        expect(document.documentElement.dataset.theme).toBe('dark');
        expect(themeToggle.getAttribute('aria-pressed')).toBe('true');
        expect(localStorage.getItem(THEME_KEY)).toBe('dark');

        fireEvent.click(themeToggle);

        expect(document.documentElement.dataset.theme).toBeUndefined();
        expect(themeToggle.getAttribute('aria-pressed')).toBe('false');
        expect(localStorage.getItem(THEME_KEY)).toBe('light');
    });

    it('initializes dark theme from localStorage on mount', () => {
        localStorage.setItem(THEME_KEY, 'dark');
        render(<Login />);

        const themeToggle = screen.getByRole('button', { name: 'Giao diện tối' });
        expect(document.documentElement.dataset.theme).toBe('dark');
        expect(themeToggle.getAttribute('aria-pressed')).toBe('true');
    });

    it('toggles password visibility between masked and plain text', () => {
        render(<Login />);

        const passwordInput = screen.getByLabelText('Mật khẩu') as HTMLInputElement;
        expect(passwordInput.type).toBe('password');

        const showButton = screen.getByRole('button', { name: 'Hiện mật khẩu' });
        expect(showButton.textContent).toBe('Hiện');
        fireEvent.click(showButton);

        expect(passwordInput.type).toBe('text');
        const hideButton = screen.getByRole('button', { name: 'Ẩn mật khẩu' });
        expect(hideButton.textContent).toBe('Ẩn');
    });

    it('submits remember: false by default and redirects on success', async () => {
        render(<Login />);

        fireEvent.change(screen.getByLabelText('Tên đăng nhập'), { target: { value: 'alice' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'secret' } });
        fireEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));

        await waitFor(() => expect(visitMock).toHaveBeenCalledWith('/'));
        expect(fetchMock).toHaveBeenCalledTimes(1);
        const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
        expect(url).toBe('/api/v1/auth/login');
        expect(JSON.parse(init.body as string)).toEqual({
            username: 'alice',
            password: 'secret',
            remember: false,
        });
    });

    it('submits remember: true when the remember switch is enabled', async () => {
        render(<Login />);

        fireEvent.change(screen.getByLabelText('Tên đăng nhập'), { target: { value: 'alice' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'secret' } });
        fireEvent.click(screen.getByRole('switch', { name: 'Ghi nhớ trên trình duyệt này' }));
        fireEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));

        await waitFor(() => expect(visitMock).toHaveBeenCalledWith('/'));
        const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
        expect(JSON.parse(init.body as string)).toEqual({
            username: 'alice',
            password: 'secret',
            remember: true,
        });
    });

    it('returns to the Nextcloud login flow link after signing in', async () => {
        const flow = '/index.php/login/v2/flow/abc123';
        render(<Login redirect={flow} />);

        fireEvent.change(screen.getByLabelText('Tên đăng nhập'), { target: { value: 'alice' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'secret' } });
        fireEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));

        await waitFor(() => expect(visitMock).toHaveBeenCalledWith(flow));
        expect(visitMock).not.toHaveBeenCalledWith('/');
    });

    it('displays login error and clears it when editing credentials', async () => {
        fetchMock.mockResolvedValueOnce(
            mockJsonResponse({ success: false, message: 'Thông tin đăng nhập không đúng.' }, false, 401),
        );
        render(<Login />);

        fireEvent.change(screen.getByLabelText('Tên đăng nhập'), { target: { value: 'alice' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'wrong' } });
        fireEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));

        const alert = await screen.findByRole('alert');
        expect(alert.textContent).toBe('Thông tin đăng nhập không đúng.');

        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'wrong2' } });
        expect(screen.queryByRole('alert')).toBeNull();
    });
});
