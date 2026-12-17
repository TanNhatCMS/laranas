import { usePage } from '@inertiajs/react';
import { useState } from 'react';
import AdminShell from '../components/AdminShell';
import { apiPost } from '../lib/api';
import type { SharedProps } from '../types/models';

export default function Register() {
    const { auth } = usePage<SharedProps>().props;
    const [name, setName] = useState('');
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');
    const [passwordConfirmation, setPasswordConfirmation] = useState('');
    const [showPassword, setShowPassword] = useState(false);
    const [message, setMessage] = useState('');
    const [error, setError] = useState('');
    const [inProcess, setInProcess] = useState(false);

    async function createAccount(event: React.FormEvent) {
        event.preventDefault();
        setMessage('');
        setError('');
        setInProcess(true);
        try {
            const res = await apiPost('/api/v1/auth/register', {
                name,
                username,
                password,
                password_confirmation: passwordConfirmation,
            });
            if (res.success) {
                setName('');
                setUsername('');
                setPassword('');
                setPasswordConfirmation('');
                setMessage('Tạo người dùng mới thành công');
            } else {
                setError(res.message ?? 'Không tạo được người dùng.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tạo được người dùng.');
        } finally {
            setInProcess(false);
        }
    }

    return (
        <AdminShell title="Tạo người dùng" description={`Đang đăng nhập: ${auth.user?.username ?? '—'}`}>
            <form onSubmit={createAccount} className="sheet form-stack" style={{ maxWidth: 480 }}>
                <div className="form-field">
                    <label htmlFor="name">Họ tên</label>
                    <input id="name" value={name} onChange={(e) => setName(e.target.value)} required />
                </div>
                <div className="form-field">
                    <label htmlFor="username">Tên đăng nhập</label>
                    <input
                        id="username"
                        value={username}
                        onChange={(e) => setUsername(e.target.value)}
                        required
                        autoComplete="username"
                        autoCapitalize="none"
                    />
                </div>
                <div className="form-field">
                    <label htmlFor="password">Mật khẩu</label>
                    <input
                        id="password"
                        type={showPassword ? 'text' : 'password'}
                        value={password}
                        onChange={(e) => setPassword(e.target.value)}
                        required
                        autoComplete="new-password"
                    />
                </div>
                <div className="form-field">
                    <label htmlFor="password_confirmation">Nhập lại mật khẩu</label>
                    <input
                        id="password_confirmation"
                        type={showPassword ? 'text' : 'password'}
                        value={passwordConfirmation}
                        onChange={(e) => setPasswordConfirmation(e.target.value)}
                        required
                        autoComplete="new-password"
                    />
                </div>
                {message && (
                    <p role="status" className="notice" data-tone="success">
                        {message}
                    </p>
                )}
                {error && (
                    <p role="alert" className="notice" data-tone="danger">
                        {error}
                    </p>
                )}
                <div className="form-actions">
                    <button type="submit" disabled={inProcess} className="btn btn-primary">
                        {inProcess ? 'Đang tạo…' : 'Tạo người dùng'}
                    </button>
                    <button
                        type="button"
                        onClick={() => setShowPassword((v) => !v)}
                        aria-pressed={showPassword}
                        className="btn"
                    >
                        {showPassword ? 'Ẩn mật khẩu' : 'Hiện mật khẩu'}
                    </button>
                </div>
            </form>
        </AdminShell>
    );
}
