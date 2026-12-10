import { formatTime } from '../../components/AreaListing';
import TopMenu from '../../components/TopMenu';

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

function statusClass(status: string): string {
    if (status === 'ok') return 'text-green-700';
    if (status === 'warning' || status === 'skipped') return 'text-yellow-700';
    return 'text-red-700';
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
        <div className="min-h-screen bg-gray-50 pt-16">
            <TopMenu />
            <main className="mx-auto max-w-5xl px-4 py-4">
                <h1 className="mb-4 text-xl font-semibold">Sức khỏe hệ thống</h1>
                {snapshot ? (
                    <>
                        <p className="mb-3 text-sm text-gray-600">Lần kiểm tra gần nhất: {formatTime(finished)}</p>
                        <div className="overflow-x-auto rounded-lg border border-gray-200 bg-white">
                            <table className="w-full text-sm">
                                <thead>
                                    <tr className="border-b bg-gray-50 text-left">
                                        <th className="px-3 py-2">Kiểm tra</th>
                                        <th className="px-3 py-2">Trạng thái</th>
                                        <th className="px-3 py-2">Tóm tắt</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {snapshot.check_results.map((check) => (
                                        <tr key={check.name} className="border-b last:border-0">
                                            <td className="px-3 py-2">{check.label}</td>
                                            <td className={`px-3 py-2 font-medium ${statusClass(check.status)}`}>
                                                {STATUS_LABEL[check.status] ?? check.status}
                                            </td>
                                            <td className="px-3 py-2">
                                                {check.short_summary || check.notification_message || '—'}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    </>
                ) : (
                    <p className="rounded bg-yellow-50 px-3 py-2 text-sm text-yellow-800">
                        Chưa có kết quả kiểm tra nào.
                    </p>
                )}
                <h2 className="mb-2 mt-6 font-semibold">Công cụ tối ưu ảnh</h2>
                <ul className="divide-y rounded-lg border border-gray-200 bg-white text-sm">
                    {optimizer_tools.map((tool) => (
                        <li key={tool.name} className="flex justify-between px-3 py-2">
                            <span>{tool.name}</span>
                            <span className={tool.available ? 'text-green-700' : 'text-red-700'}>
                                {tool.available ? 'Có sẵn' : 'Không tìm thấy'}
                            </span>
                        </li>
                    ))}
                </ul>
            </main>
        </div>
    );
}
