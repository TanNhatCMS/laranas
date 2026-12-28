import { Head, router } from '@inertiajs/react';
import { useState } from 'react';
import '../../css/login.css';
import { apiPost } from '../lib/api';
import { useTheme } from '../lib/useTheme';

function ThemeIcon({ dark }: { dark: boolean }) {
    return (
        <svg
            className="theme-icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            {dark ? (
                <path d="M20.9 14.1A9 9 0 0 1 9.9 3.1a9 9 0 1 0 11 11Z" />
            ) : (
                <>
                    <circle cx="12" cy="12" r="4" />
                    <path d="M12 2.5v2m0 15v2M2.5 12h2m15 0h2M5.3 5.3l1.4 1.4m10.6 10.6 1.4 1.4m0-13.4-1.4 1.4M6.7 17.3l-1.4 1.4" />
                </>
            )}
        </svg>
    );
}

type LoginProps = {
    /** Link của luồng đăng nhập client Nextcloud; đăng nhập xong thì quay lại đó. */
    redirect?: string | null;
};

export default function Login({ redirect }: LoginProps = {}) {
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');
    const [showPassword, setShowPassword] = useState(false);
    const [remember, setRemember] = useState(false);
    const [error, setError] = useState('');
    const [inProcess, setInProcess] = useState(false);
    const [dark, toggleTheme] = useTheme();

    async function login(event: React.FormEvent) {
        event.preventDefault();
        setError('');
        setInProcess(true);
        try {
            const res = await apiPost('/api/v1/auth/login', { username, password, remember });
            if (res.success) {
                router.visit(redirect || '/');
            } else {
                setError(res.message ?? 'Lỗi khi đăng nhập, thử lại!');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Lỗi khi đăng nhập, thử lại!');
        } finally {
            setInProcess(false);
        }
    }

    const invalid = error ? { 'aria-invalid': true as const, 'aria-describedby': 'login-error' } : {};

    return (
        <main className="soft-ui login-screen" aria-labelledby="login-title">
            <Head title="Đăng nhập" />
            <div className="login-card">
                <div className="login-content">
                    <header className="login-heading">
                        <div>
                            <h1 id="login-title">Đăng nhập</h1>
                            <p>LaraNAS</p>
                        </div>
                        <button
                            type="button"
                            className="login-theme-toggle"
                            onClick={toggleTheme}
                            aria-label="Giao diện tối"
                            aria-pressed={dark}
                            title={dark ? 'Chuyển sang giao diện sáng' : 'Chuyển sang giao diện tối'}
                        >
                            <span className="theme-icon-frame" aria-hidden="true">
                                <ThemeIcon dark={dark} />
                            </span>
                        </button>
                    </header>
                    <form onSubmit={login} className="login-form">
                        <div className="login-field">
                            <label htmlFor="username">Tên đăng nhập</label>
                            <input
                                id="username"
                                value={username}
                                placeholder="Nhập tên đăng nhập"
                                onChange={(e) => {
                                    setUsername(e.target.value);
                                    if (error) setError('');
                                }}
                                required
                                autoComplete="username"
                                autoCapitalize="none"
                                {...invalid}
                            />
                        </div>
                        <div className="login-field">
                            <label htmlFor="password">Mật khẩu</label>
                            <div className="login-password">
                                <input
                                    id="password"
                                    type={showPassword ? 'text' : 'password'}
                                    value={password}
                                    onChange={(e) => {
                                        setPassword(e.target.value);
                                        if (error) setError('');
                                    }}
                                    required
                                    autoComplete="current-password"
                                    {...invalid}
                                />
                                <button
                                    type="button"
                                    onClick={() => setShowPassword((v) => !v)}
                                    aria-controls="password"
                                    aria-label={showPassword ? 'Ẩn mật khẩu' : 'Hiện mật khẩu'}
                                >
                                    {showPassword ? 'Ẩn' : 'Hiện'}
                                </button>
                            </div>
                        </div>
                        {error && (
                            <p id="login-error" className="login-error" role="alert">
                                {error}
                            </p>
                        )}
                        <div className="login-actions">
                            <label className="login-remember" htmlFor="login-remember">
                                <span>Ghi nhớ trên trình duyệt này</span>
                                <input
                                    id="login-remember"
                                    type="checkbox"
                                    role="switch"
                                    className="switch"
                                    checked={remember}
                                    onChange={(e) => setRemember(e.target.checked)}
                                />
                            </label>
                            <button type="submit" disabled={inProcess} className="login-submit">
                                {inProcess ? 'Đang đăng nhập…' : 'Đăng nhập'}
                            </button>
                        </div>
                    </form>
                </div>
            </div>
        </main>
    );
}
