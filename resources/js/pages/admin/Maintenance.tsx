import { Alert, Button, Popconfirm, Table, Tag, Typography } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { formatTime } from '../../components/AreaListing';
import { useAccess } from '../../lib/access';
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

/** Bảo trì dữ liệu: chạy tay các tác vụ dọn chunk và xem lịch sử các lần chạy (cần quyền `maintenance.run` để chạy). */
export default function Maintenance() {
    const canRun = useAccess().can('maintenance.run');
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
            {notice && <Alert type="success" showIcon title={notice} style={{ marginBottom: 16 }} />}
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            <Table<string>
                rowKey={(task) => task}
                dataSource={tasks}
                pagination={false}
                loading={loading}
                scroll={{ x: 'max-content' }}
                columns={[
                    {
                        title: 'Tác vụ',
                        key: 'task',
                        render: (_, task) => (
                            <>
                                <strong>{TASK_INFO[task]?.label ?? task}</strong>
                                <div>
                                    <Typography.Text type="secondary">{TASK_INFO[task]?.help}</Typography.Text>
                                </div>
                            </>
                        ),
                    },
                    {
                        title: 'Lần chạy gần nhất',
                        key: 'latest',
                        render: (_, task) => {
                            const latest = data?.latest[task];
                            return latest ? (
                                <>
                                    {formatTime(latest.finished_at)}{' '}
                                    <Tag color={latest.succeeded ? 'success' : 'error'}>
                                        {latest.succeeded ? 'Thành công' : 'Lỗi'}
                                    </Tag>
                                </>
                            ) : (
                                'Chưa chạy lần nào'
                            );
                        },
                    },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        hidden: !canRun,
                        render: (_, task) => (
                            <Popconfirm
                                title={`Chạy "${TASK_INFO[task]?.label ?? task}" ngay bây giờ?`}
                                okText="Chạy"
                                cancelText="Hủy"
                                onConfirm={() => void run(task)}
                            >
                                <Button size="small">Chạy ngay</Button>
                            </Popconfirm>
                        ),
                    },
                ]}
            />
            <Typography.Title level={4} style={{ marginTop: 24 }}>
                Lịch sử chạy
            </Typography.Title>
            <Table<Run>
                rowKey="id"
                dataSource={data?.runs ?? []}
                loading={loading}
                pagination={false}
                scroll={{ x: 'max-content' }}
                locale={{ emptyText: 'Chưa có lần chạy nào.' }}
                columns={[
                    {
                        title: 'Xong lúc',
                        dataIndex: 'finished_at',
                        key: 'finished',
                        render: (value: string) => formatTime(value),
                    },
                    { title: 'Tác vụ', key: 'task', render: (_, r) => TASK_INFO[r.task]?.label ?? r.task },
                    {
                        title: 'Kết quả',
                        key: 'result',
                        render: (_, r) => (
                            <Tag color={r.succeeded ? 'success' : 'error'}>{r.succeeded ? 'Thành công' : 'Lỗi'}</Tag>
                        ),
                    },
                    { title: 'Chi tiết', key: 'details', render: (_, r) => reportText(r) },
                ]}
            />
        </AdminShell>
    );
}
