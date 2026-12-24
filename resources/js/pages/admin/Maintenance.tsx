import { Button, Popconfirm } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { formatTime } from '../../components/AreaListing';
import Spinner from '../../components/Spinner';
import { apiPost } from '../../lib/api';

interface Run {
    id: number;
    task: string;
    succeeded: boolean;
    report: Record<string, number> | null;
    error: string | null;
    started_at: string;
    finished_at: string;
}

interface RunsPage {
    tasks: string[];
    latest: Record<string, { succeeded: boolean; finished_at: string; error?: string | null } | null>;
    runs: Run[];
}

export const TASK_INFO: Record<string, { label: string; help: string }> = {
    'chunks:gc': { label: 'Dọn chunk mồ côi', help: 'Xóa dữ liệu không còn tệp nào dùng. Tự chạy lúc 02:30 mỗi ngày.' },
    'chunks:reconcile': {
        label: 'Đối soát chunk',
        help: 'Đếm lại số tệp dùng mỗi chunk và xóa object thừa. Tự chạy mỗi tuần.',
    },
    'chunks:tier': {
        label: 'Chuyển chunk sang ổ lạnh',
        help: 'Chuyển phiên bản cũ ít đọc sang ổ lạnh, nếu có. Tự chạy mỗi ngày.',
    },
};

const REPORT_LABELS: Record<string, string> = {
    deleted_blobs: 'chunk đã xóa',
    expired_negotiations: 'phiên tải hết hạn',
    fixed_counts: 'bộ đếm đã sửa',
    orphan_objects: 'object thừa đã xóa',
    moved: 'chunk đã chuyển',
    failed: 'lỗi',
};

/** Tóm tắt kết quả của một lần chạy thành một câu ngắn. */
export function reportText(run: Run): string {
    if (!run.succeeded) return run.error ?? 'Lỗi không rõ';
    if (!run.report) return '';
    return Object.entries(run.report)
        .map(([key, value]) => `${value} ${REPORT_LABELS[key] ?? key}`)
        .join(', ');
}

/** Bảo trì dữ liệu: chạy tay các tác vụ dọn chunk và xem lịch sử các lần chạy (chỉ admin). */
export default function Maintenance() {
    const [data, setData] = useState<RunsPage | null>(null);
    const [loading, setLoading] = useState(true);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');

    const load = useCallback(async () => {
        setLoading(true);
        try {
            const res = await apiPost<RunsPage>('/api/v1/admin/maintenance/runs', { limit: 50 });
            if (res.success && res.data) {
                setData(res.data);
            } else {
                setError(res.message ?? 'Không tải được lịch sử bảo trì.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được lịch sử bảo trì.');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void load();
    }, [load]);

    async function run(task: string) {
        setNotice('');
        setError('');
        try {
            const res = await apiPost('/api/v1/admin/maintenance/runs/create', { task });
            if (res.success) {
                setNotice(`Đã xếp "${TASK_INFO[task]?.label ?? task}" vào hàng đợi. Bấm Tải lại để xem kết quả.`);
            } else {
                setError(res.message ?? 'Không chạy được tác vụ.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không chạy được tác vụ.');
        }
    }

    const tasks = data?.tasks ?? Object.keys(TASK_INFO);

    return (
        <AdminShell
            title="Bảo trì dữ liệu"
            description="Tác vụ chạy qua hàng đợi, cần queue worker đang chạy."
            actions={<Button onClick={() => void load()}>Tải lại</Button>}
        >
            {notice && (
                <p role="status" className="notice" data-tone="success">
                    {notice}
                </p>
            )}
            {error && (
                <p role="alert" className="notice" data-tone="danger">
                    {error}
                </p>
            )}
            <div className="table-shell">
                <table className="data-table">
                    <thead>
                        <tr>
                            <th>Tác vụ</th>
                            <th>Lần chạy gần nhất</th>
                            <th>Thao tác</th>
                        </tr>
                    </thead>
                    <tbody>
                        {tasks.map((task) => {
                            const latest = data?.latest[task];
                            return (
                                <tr key={task}>
                                    <td>
                                        <strong>{TASK_INFO[task]?.label ?? task}</strong>
                                        <div className="text-xs text-gray-500">{TASK_INFO[task]?.help}</div>
                                    </td>
                                    <td>
                                        {latest
                                            ? `${formatTime(latest.finished_at)} · ${latest.succeeded ? 'Thành công' : 'Lỗi'}`
                                            : 'Chưa chạy lần nào'}
                                    </td>
                                    <td>
                                        <Popconfirm
                                            title={`Chạy "${TASK_INFO[task]?.label ?? task}" ngay bây giờ?`}
                                            okText="Chạy"
                                            cancelText="Hủy"
                                            onConfirm={() => void run(task)}
                                        >
                                            <Button size="small">Chạy ngay</Button>
                                        </Popconfirm>
                                    </td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </div>
            <h2 className="mt-4 text-base font-semibold">Lịch sử chạy</h2>
            {loading ? (
                <Spinner />
            ) : (
                <div className="table-shell">
                    <table className="data-table">
                        <thead>
                            <tr>
                                <th>Xong lúc</th>
                                <th>Tác vụ</th>
                                <th>Kết quả</th>
                                <th>Chi tiết</th>
                            </tr>
                        </thead>
                        <tbody>
                            {(data?.runs ?? []).map((r) => (
                                <tr key={r.id}>
                                    <td>{formatTime(r.finished_at)}</td>
                                    <td>{TASK_INFO[r.task]?.label ?? r.task}</td>
                                    <td>{r.succeeded ? 'Thành công' : 'Lỗi'}</td>
                                    <td className="text-xs">{reportText(r)}</td>
                                </tr>
                            ))}
                            {(data?.runs ?? []).length === 0 && (
                                <tr>
                                    <td colSpan={4}>Chưa có lần chạy nào.</td>
                                </tr>
                            )}
                        </tbody>
                    </table>
                </div>
            )}
        </AdminShell>
    );
}
