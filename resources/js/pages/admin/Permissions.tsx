import { Alert, Button, Popconfirm, Space, Table, Tag, Typography } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import type { SystemPermission } from '../../components/access/PermissionChecklist';
import { apiPost } from '../../lib/api';

interface PermissionRow extends SystemPermission {
    users_count: number;
    roles: { id: number; name: string }[];
}

/** Danh mục quyền hệ thống. Quyền do phần mềm định nghĩa nên chỉ xem; quyền cũ không còn dùng thì xóa được. */
export default function Permissions() {
    const [permissions, setPermissions] = useState<PermissionRow[]>([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [deleting, setDeleting] = useState<number | null>(null);

    const load = useCallback(async () => {
        setLoading(true);
        setError('');
        try {
            const res = await apiPost<{ permissions: PermissionRow[] }>('/api/v1/admin/permissions');
            if (res.success) setPermissions(res.data?.permissions ?? []);
            else setError(res.message ?? 'Không tải được danh sách quyền.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được danh sách quyền.');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void load();
    }, [load]);

    async function removePermission(permission: PermissionRow) {
        setError('');
        setNotice('');
        setDeleting(permission.id);
        try {
            const res = await apiPost('/api/v1/admin/permissions/delete', { id: permission.id });
            if (!res.success) {
                setError(res.message ?? 'Không xóa được quyền.');
                return;
            }
            setNotice(`Đã xóa quyền "${permission.name}".`);
            await load();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không xóa được quyền.');
        } finally {
            setDeleting(null);
        }
    }

    return (
        <AdminShell
            title="Quyền hệ thống"
            description="Mỗi quyền mở một phần khu quản trị. Gán quyền qua vai trò, hoặc gán thêm cho từng người ở trang Người dùng."
        >
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            {notice && (
                <Alert
                    type="success"
                    showIcon
                    title={notice}
                    closable
                    onClose={() => setNotice('')}
                    style={{ marginBottom: 16 }}
                />
            )}

            <Table<PermissionRow>
                rowKey="id"
                loading={loading}
                dataSource={permissions}
                pagination={false}
                scroll={{ x: 'max-content' }}
                locale={{ emptyText: 'Chưa có quyền nào.' }}
                columns={[
                    { title: 'Nhóm', dataIndex: 'group', width: 170 },
                    {
                        title: 'Quyền',
                        key: 'label',
                        render: (_: unknown, row) => (
                            <>
                                <Space size="small">
                                    <Typography.Text strong>{row.label}</Typography.Text>
                                    {row.in_catalog && <Typography.Text code>{row.name}</Typography.Text>}
                                </Space>
                                <div>
                                    <Typography.Text type="secondary">
                                        {row.in_catalog
                                            ? row.description
                                            : 'Phần mềm không còn kiểm tra quyền này; có thể xóa.'}
                                    </Typography.Text>
                                </div>
                            </>
                        ),
                    },
                    {
                        title: 'Vai trò đang có',
                        dataIndex: 'roles',
                        render: (roles: PermissionRow['roles']) => (
                            <Space wrap size={[4, 4]}>
                                <Tag color="red">admin</Tag>
                                {roles
                                    .filter((role) => role.name !== 'admin')
                                    .map((role) => (
                                        <Tag key={role.id}>{role.name}</Tag>
                                    ))}
                            </Space>
                        ),
                    },
                    {
                        title: 'Gán thêm',
                        dataIndex: 'users_count',
                        width: 130,
                        render: (count: number) => `${count} người dùng`,
                    },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        width: 100,
                        render: (_: unknown, row) =>
                            row.in_catalog ? null : (
                                <Popconfirm
                                    title={`Xóa quyền "${row.name}"?`}
                                    description="Thao tác này sẽ gỡ quyền khỏi mọi vai trò và người dùng."
                                    okText="Xóa"
                                    cancelText="Hủy"
                                    okButtonProps={{ danger: true }}
                                    onConfirm={() => void removePermission(row)}
                                >
                                    <Button size="small" danger loading={deleting === row.id}>
                                        Xóa
                                    </Button>
                                </Popconfirm>
                            ),
                    },
                ]}
            />
        </AdminShell>
    );
}
