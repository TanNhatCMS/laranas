import { ReloadOutlined, SearchOutlined } from '@ant-design/icons';
import { router } from '@inertiajs/react';
import { Alert, Button, Card, Input } from 'antd';
import { Component, useCallback, useEffect, useState, type FormEvent, type ReactNode } from 'react';
import { apiPost } from '../../lib/api';
import AdminShell from '../AdminShell';
import Spinner from '../Spinner';
import { WIDGETS, type WidgetResult } from './widgets';

interface DashboardData {
    role: string;
    widgets: Record<string, WidgetResult>;
}

/** A widget whose render throws shows its own error instead of blanking the whole page. */
class WidgetBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
    state = { failed: false };

    static getDerivedStateFromError() {
        return { failed: true };
    }

    render() {
        return this.state.failed ? (
            <Alert type="error" showIcon title="Không hiển thị được mục này." />
        ) : (
            this.props.children
        );
    }
}

/**
 * Role dashboard: one `POST /api/v1/dashboard` returns the caller's widgets (chosen by the server
 * from the user's role), each as `{data}` or `{error}`. Widgets render in the server's order.
 */
export default function RoleDashboardPage({
    title,
    description,
    notice,
    admin = false,
    view,
}: {
    title: string;
    description: string;
    notice?: string;
    admin?: boolean;
    view: 'member' | 'manager' | 'admin';
}) {
    const [data, setData] = useState<DashboardData | null>(null);
    const [error, setError] = useState('');
    const [loading, setLoading] = useState(true);
    const [query, setQuery] = useState('');

    const load = useCallback(async () => {
        setLoading(true);
        setError('');
        try {
            const res = await apiPost<DashboardData>('/api/v1/dashboard', { view });
            if (res.success && res.data) setData(res.data);
            else setError(res.message ?? 'Không tải được bảng điều khiển.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được bảng điều khiển.');
        } finally {
            setLoading(false);
        }
    }, [view]);

    useEffect(() => {
        void load();
    }, [load]);

    function search(event: FormEvent) {
        event.preventDefault();
        const q = query.trim();
        if (q) router.visit(`/?q=${encodeURIComponent(q)}`);
    }

    return (
        <AdminShell
            title={title}
            description={description}
            actions={
                <>
                    {admin ? (
                        <Input.Search
                            aria-label="Tìm tệp, thư mục"
                            placeholder="Tìm tệp, thư mục…"
                            value={query}
                            onChange={(e) => setQuery(e.target.value)}
                            onSearch={(value) => {
                                const q = value.trim();
                                if (q) router.visit(`/?q=${encodeURIComponent(q)}`);
                            }}
                        />
                    ) : (
                        <form onSubmit={search} aria-label="Tìm kiếm nhanh" className="quick-search">
                            <SearchOutlined aria-hidden="true" />
                            <input
                                type="search"
                                value={query}
                                onChange={(e) => setQuery(e.target.value)}
                                placeholder="Tìm tệp, thư mục…"
                                aria-label="Tìm tệp, thư mục"
                                className="quick-search-input"
                            />
                        </form>
                    )}
                    {admin ? (
                        <Button icon={<ReloadOutlined />} onClick={() => void load()} loading={loading}>
                            Tải lại
                        </Button>
                    ) : (
                        <button type="button" onClick={() => void load()} disabled={loading} className="btn">
                            <ReloadOutlined aria-hidden="true" />
                            Tải lại
                        </button>
                    )}
                </>
            }
        >
            {notice && admin ? (
                <div role="status">
                    <Alert type="warning" showIcon title={notice} style={{ marginBottom: 16 }} />
                </div>
            ) : (
                notice && (
                    <p role="status" className="notice" data-tone="warning">
                        {notice}
                    </p>
                )
            )}
            {error && admin ? (
                <Alert type="error" showIcon title={error} />
            ) : (
                error && (
                    <p role="alert" className="notice" data-tone="danger">
                        {error}
                    </p>
                )
            )}
            {loading && !data ? (
                <Spinner />
            ) : (
                data && (
                    <div className="widget-grid">
                        {Object.entries(data.widgets).map(([key, result]) => {
                            const def = WIDGETS[key];
                            if (!def) return null;
                            if (admin)
                                return (
                                    <section
                                        key={key}
                                        aria-labelledby={`widget-${key}`}
                                        data-wide={def.wide || undefined}
                                        className="admin-widget"
                                    >
                                        <Card title={<span id={`widget-${key}`}>{def.title}</span>}>
                                            {result.error !== undefined ? (
                                                <Alert type="error" showIcon title={result.error} />
                                            ) : (
                                                <WidgetBoundary>{def.render(result.data)}</WidgetBoundary>
                                            )}
                                        </Card>
                                    </section>
                                );
                            return (
                                <section
                                    key={key}
                                    aria-labelledby={`widget-${key}`}
                                    data-wide={def.wide || undefined}
                                    className="card widget"
                                    data-widget={key}
                                >
                                    <h2 id={`widget-${key}`} className="section-title">
                                        {def.title}
                                    </h2>
                                    {result.error !== undefined ? (
                                        <p role="alert" className="notice" data-tone="danger">
                                            {result.error}
                                        </p>
                                    ) : (
                                        <WidgetBoundary>{def.render(result.data)}</WidgetBoundary>
                                    )}
                                </section>
                            );
                        })}
                    </div>
                )
            )}
        </AdminShell>
    );
}
