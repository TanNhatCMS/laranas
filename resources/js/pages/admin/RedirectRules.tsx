import { useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import Spinner from '../../components/Spinner';
import { apiGet } from '../../lib/api';

interface Rule {
    from: string;
    to: string;
    status: number;
}

/** Quy tắc chuyển hướng URL cũ sang URL mới (chỉ đọc; quy tắc khai báo trong mã nguồn). */
export default function RedirectRules() {
    const [rules, setRules] = useState<Rule[]>([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');

    useEffect(() => {
        apiGet<{ rules: Rule[] }>('/api/v1/admin/redirect-rules')
            .then((res) => {
                if (res.success) {
                    setRules(res.data?.rules ?? []);
                } else {
                    setError(res.message ?? 'Không tải được quy tắc chuyển hướng.');
                }
            })
            .catch((err: unknown) =>
                setError(err instanceof Error ? err.message : 'Không tải được quy tắc chuyển hướng.'),
            )
            .finally(() => setLoading(false));
    }, []);

    return (
        <AdminShell
            title="Quy tắc chuyển hướng"
            description="Đường dẫn cũ được chuyển sang đường dẫn mới. Quy tắc nằm trong mã nguồn (LEGACY_REDIRECTS), sửa ở đó rồi triển khai lại."
        >
            {error && (
                <p role="alert" className="notice" data-tone="danger">
                    {error}
                </p>
            )}
            {loading ? (
                <Spinner />
            ) : (
                <div className="table-shell">
                    <table className="data-table">
                        <thead>
                            <tr>
                                <th>Từ</th>
                                <th>Đến</th>
                                <th>Mã HTTP</th>
                            </tr>
                        </thead>
                        <tbody>
                            {rules.map((rule) => (
                                <tr key={rule.from}>
                                    <td>
                                        <code>{rule.from}</code>
                                    </td>
                                    <td>
                                        <code>{rule.to}</code>
                                    </td>
                                    <td>{rule.status}</td>
                                </tr>
                            ))}
                            {rules.length === 0 && (
                                <tr>
                                    <td colSpan={3}>Chưa có quy tắc chuyển hướng nào.</td>
                                </tr>
                            )}
                        </tbody>
                    </table>
                </div>
            )}
        </AdminShell>
    );
}
