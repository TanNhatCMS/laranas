import { usePage } from '@inertiajs/react';
import { useState } from 'react';
import TopMenu from '../components/TopMenu';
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
        <div className="min-h-screen bg-gray-50 pt-16">
            <TopMenu />
            <div className="mx-auto mt-8 max-w-md rounded-lg border border-gray-200 bg-white p-6 shadow-sm">
                <h1 className="mb-1 text-xl font-semibold text-gray-900">Tạo người dùng</h1>
                <p className="mb-4 text-sm text-gray-500">Đang đăng nhập: {auth.user?.username ?? '—'}</p>
                <form onSubmit={createAccount} className="space-y-4">
                    <div>
                        <label htmlFor="name" className="block text-sm font-medium text-gray-700">
                            Họ tên
                        </label>
                        <input
                            id="name"
                            value={name}
                            onChange={(e) => setName(e.target.value)}
                            required
                            className="mt-1 w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                    </div>
                    <div>
                        <label htmlFor="username" className="block text-sm font-medium text-gray-700">
                            Tên đăng nhập
                        </label>
                        <input
                            id="username"
                            value={username}
                            onChange={(e) => setUsername(e.target.value)}
                            required
                            autoComplete="username"
                            className="mt-1 w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                    </div>
                    <div>
                        <label htmlFor="password" className="block text-sm font-medium text-gray-700">
                            Mật khẩu
                        </label>
                        <input
                            id="password"
                            type={showPassword ? 'text' : 'password'}
                            value={password}
                            onChange={(e) => setPassword(e.target.value)}
                            required
                            autoComplete="new-password"
                            className="mt-1 w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                    </div>
                    <div>
                        <label htmlFor="password_confirmation" className="block text-sm font-medium text-gray-700">
                            Nhập lại mật khẩu
                        </label>
                        <input
                            id="password_confirmation"
                            type={showPassword ? 'text' : 'password'}
                            value={passwordConfirmation}
                            onChange={(e) => setPasswordConfirmation(e.target.value)}
                            required
                            autoComplete="new-password"
                            className="mt-1 w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                    </div>
                    <button type="button" onClick={() => setShowPassword((v) => !v)} className="text-xs text-gray-500">
                        {showPassword ? 'Ẩn mật khẩu' : 'Hiện mật khẩu'}
                    </button>
                    {message && <p className="text-sm text-green-600">{message}</p>}
                    {error && <p className="text-sm text-red-600">{error}</p>}
                    <button
                        type="submit"
                        disabled={inProcess}
                        className="w-full rounded-md bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50"
                    >
                        {inProcess ? 'Đang tạo…' : 'Tạo người dùng'}
                    </button>
                </form>
            </div>
        </div>
    );
}
