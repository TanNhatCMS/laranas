import { formatTime } from '../../components/AreaListing';
import AdminShell from '../../components/AdminShell';

interface CheckResult {
    name: string;
    label: string;
    status: string;
    short_summary?: string;
    notification_message?: string;
}

interface Snapshot {
    finished_at: number;
    check_results: CheckResult[];
}

interface ToolStatus {
    name: string;
    available: boolean;
}

const STATUS_LABEL: Record<string, string> = {
    ok: 'Tốt',
    warning: 'Cảnh báo',
    failed: 'Lỗi',
    crashed: 'Sự cố',
    skipped: 'Bỏ qua',
};

function statusTone(status: string): string {
    if (status === 'ok') return 'success';
    if (status === 'warning' || status === 'skipped') return 'warning';
    return 'danger';
}

/** Kết quả kiểm tra sức khỏe hệ thống mới nhất (chỉ admin). */
export default function Health({
    snapshot,
    optimizer_tools,
}: {
    snapshot: Snapshot | null;
    optimizer_tools: ToolStatus[];
}) {
    const finished = snapshot ? new Date(snapshot.finished_at * 1000).toISOString() : null;
    return (
        <AdminShell
            title="Sức khỏe hệ thống"
            description={snapshot ? `Lần kiểm tra gần nhất: ${formatTime(finished)}` : undefined}
        >
            <div className="stack">
                {snapshot ? (
                    <div className="table-shell">
                        <table className="data-table">
                            <thead>
                                <tr>
                                    <th>Kiểm tra</th>
                                    <th>Trạng thái</th>
                                    <th>Tóm tắt</th>
                                </tr>
                            </thead>
                            <tbody>
                                {snapshot.check_results.map((check) => (
                                    <tr key={check.name}>
                                        <td>{check.label}</td>
                                        <td>
                                            <span className="badge" data-tone={statusTone(check.status)}>
                                                {STATUS_LABEL[check.status] ?? check.status}
                                            </span>
                                        </td>
                                        <td>{check.short_summary || check.notification_message || '—'}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                ) : (
                    <p className="notice" data-tone="warning">
                        Chưa có kết quả kiểm tra nào.
                    </p>
                )}
                <section className="card" aria-labelledby="optimizer-tools">
                    <h2 id="optimizer-tools" className="section-title">
                        Công cụ tối ưu ảnh
                    </h2>
                    <ul className="list-rows">
                        {optimizer_tools.map((tool) => (
                            <li key={tool.name}>
                                <span>{tool.name}</span>
                                <span className="badge" data-tone={tool.available ? 'success' : 'danger'}>
                                    {tool.available ? 'Có sẵn' : 'Không tìm thấy'}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            </div>
        </AdminShell>
    );
}
