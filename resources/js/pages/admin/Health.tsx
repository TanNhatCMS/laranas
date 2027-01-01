import { Alert, Card, List, Table, Tag } from 'antd';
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

/** Số lần một người hoặc một mạng bị từ chối trong 24 giờ. */
interface Denials {
    user_id: number | null;
    user_name: string | null;
    username: string | null;
    network: string;
    hits: number;
    last_path: string;
    last_at: string;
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
    return 'error';
}

/** Kết quả kiểm tra sức khỏe hệ thống mới nhất (chỉ admin). */
export default function Health({
    snapshot,
    optimizer_tools,
    denials,
}: {
    snapshot: Snapshot | null;
    optimizer_tools: ToolStatus[];
    /** Null khi người xem không có quyền xem nhật ký. */
    denials?: Denials[] | null;
}) {
    const finished = snapshot ? new Date(snapshot.finished_at * 1000).toISOString() : null;
    return (
        <AdminShell
            title="Sức khỏe hệ thống"
            description={snapshot ? `Lần kiểm tra gần nhất: ${formatTime(finished)}` : undefined}
        >
            <div className="stack">
                {snapshot ? (
                    <Table<CheckResult>
                        rowKey="name"
                        dataSource={snapshot.check_results}
                        pagination={false}
                        scroll={{ x: 'max-content' }}
                        columns={[
                            { title: 'Kiểm tra', dataIndex: 'label', key: 'label' },
                            {
                                title: 'Trạng thái',
                                key: 'status',
                                render: (_, check) => (
                                    <Tag color={statusTone(check.status)}>
                                        {STATUS_LABEL[check.status] ?? check.status}
                                    </Tag>
                                ),
                            },
                            {
                                title: 'Tóm tắt',
                                key: 'summary',
                                render: (_, check) => check.short_summary || check.notification_message || '—',
                            },
                        ]}
                    />
                ) : (
                    <Alert type="warning" showIcon title="Chưa có kết quả kiểm tra nào." />
                )}
                {denials && (
                    <Card title="Bị từ chối truy cập (403) trong 24 giờ">
                        <Table<Denials>
                            rowKey={(row) => `${row.user_id ?? 'guest'}-${row.network}`}
                            dataSource={denials}
                            pagination={false}
                            scroll={{ x: 'max-content' }}
                            locale={{ emptyText: 'Không có lần nào.' }}
                            columns={[
                                {
                                    title: 'Người dùng',
                                    key: 'user',
                                    render: (_, row) =>
                                        row.user_id === null
                                            ? 'Chưa đăng nhập'
                                            : row.username
                                              ? `${row.user_name ?? ''} (${row.username})`
                                              : `#${row.user_id}`,
                                },
                                { title: 'Mạng', dataIndex: 'network', key: 'network' },
                                { title: 'Số lần', dataIndex: 'hits', key: 'hits' },
                                { title: 'Đường dẫn gần nhất', dataIndex: 'last_path', key: 'path' },
                                {
                                    title: 'Lần cuối',
                                    key: 'last',
                                    render: (_, row) => formatTime(row.last_at),
                                },
                            ]}
                        />
                    </Card>
                )}
                <Card title="Công cụ tối ưu ảnh">
                    <List
                        dataSource={optimizer_tools}
                        locale={{ emptyText: 'Không có công cụ nào.' }}
                        renderItem={(tool) => (
                            <List.Item
                                extra={
                                    <Tag color={tool.available ? 'success' : 'error'}>
                                        {tool.available ? 'Có sẵn' : 'Không tìm thấy'}
                                    </Tag>
                                }
                            >
                                {tool.name}
                            </List.Item>
                        )}
                    />
                </Card>
            </div>
        </AdminShell>
    );
}
