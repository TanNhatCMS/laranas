import { router } from '@inertiajs/react';
import { useState } from 'react';
import { apiPost } from '../lib/api';

export default function Login() {
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');
    const [showPassword, setShowPassword] = useState(false);
    const [error, setError] = useState('');
    const [inProcess, setInProcess] = useState(false);

    async function login(event: React.FormEvent) {
        event.preventDefault();
        setError('');
        setInProcess(true);
        try {
            const res = await apiPost('/api/v1/auth/login', { username, password });
            if (res.success) {
                router.visit('/');
            } else {
                setError(res.message ?? 'Lỗi khi đăng nhập, thử lại!');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Lỗi khi đăng nhập, thử lại!');
        } finally {
            setInProcess(false);
        }
    }

    return (
        <div className="mx-auto mt-24 max-w-sm rounded-lg border border-gray-200 bg-white p-6 shadow-sm">
            <h1 className="mb-4 text-xl font-semibold text-gray-900">Đăng nhập</h1>
            <form onSubmit={login} className="space-y-4">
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
                    <div className="relative">
                        <input
                            id="password"
                            type={showPassword ? 'text' : 'password'}
                            value={password}
                            onChange={(e) => setPassword(e.target.value)}
                            required
                            autoComplete="current-password"
                            className="mt-1 w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                        <button
                            type="button"
                            onClick={() => setShowPassword((v) => !v)}
                            className="absolute right-2 top-1/2 -translate-y-1/2 text-xs text-gray-500"
                        >
                            {showPassword ? 'Ẩn' : 'Hiện'}
                        </button>
                    </div>
                </div>
                {error && <p className="text-sm text-red-600">{error}</p>}
                <button
                    type="submit"
                    disabled={inProcess}
                    className="w-full rounded-md bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50"
                >
                    {inProcess ? 'Đang đăng nhập…' : 'Đăng nhập'}
                </button>
            </form>
        </div>
    );
}
