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
