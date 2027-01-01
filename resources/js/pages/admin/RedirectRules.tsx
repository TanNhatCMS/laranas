import { Alert, Button, Form, Input, Modal, Popconfirm, Select, Space, Table, Tag, Typography } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { useAccess } from '../../lib/access';
import { apiGet, apiPost } from '../../lib/api';

interface Rule {
    id: number;
    from: string;
    to: string;
    status: number;
}

type RuleInput = Pick<Rule, 'from' | 'to' | 'status'>;

export default function RedirectRules() {
    const canManage = useAccess().can('redirects.manage');
    const [rules, setRules] = useState<Rule[]>([]);
    const [loading, setLoading] = useState(true);
    const [saving, setSaving] = useState(false);
    const [deleting, setDeleting] = useState<number | null>(null);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [formError, setFormError] = useState('');
    const [open, setOpen] = useState(false);
    const [editing, setEditing] = useState<Rule | null>(null);
    const [form] = Form.useForm<RuleInput>();

    const load = useCallback(async () => {
        setLoading(true);
        setError('');
        try {
            const res = await apiGet<{ rules: Rule[] }>('/api/v1/admin/redirect-rules');
            if (res.success) setRules(res.data?.rules ?? []);
            else setError(res.message ?? 'Không tải được quy tắc chuyển hướng.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được quy tắc chuyển hướng.');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void load();
    }, [load]);

    function edit(rule: Rule | null) {
        setEditing(rule);
        setFormError('');
        form.setFieldsValue(
            rule ? { from: rule.from, to: rule.to, status: rule.status } : { from: '', to: '', status: 301 },
        );
        setOpen(true);
    }

    async function save(values: RuleInput) {
        setSaving(true);
        setFormError('');
        try {
            const path = editing ? '/api/v1/admin/redirect-rules/update' : '/api/v1/admin/redirect-rules/create';
            const res = await apiPost(path, {
                ...values,
                from: values.from.trim(),
                to: values.to.trim(),
                ...(editing ? { id: editing.id } : {}),
            });
            if (!res.success) {
                setFormError(res.message ?? 'Không lưu được quy tắc.');
                return;
            }
            setOpen(false);
            setNotice(editing ? 'Đã cập nhật quy tắc chuyển hướng.' : 'Đã tạo quy tắc chuyển hướng.');
            await load();
        } catch (err) {
            setFormError(err instanceof Error ? err.message : 'Không lưu được quy tắc.');
        } finally {
            setSaving(false);
        }
    }

    async function remove(rule: Rule) {
        setError('');
        setNotice('');
        setDeleting(rule.id);
        try {
            const res = await apiPost('/api/v1/admin/redirect-rules/delete', { id: rule.id });
            if (!res.success) {
                setError(res.message ?? 'Không xóa được quy tắc.');
                return;
            }
            setNotice('Đã xóa quy tắc chuyển hướng.');
            await load();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không xóa được quy tắc.');
        } finally {
            setDeleting(null);
        }
    }

    return (
        <AdminShell
            title="Quy tắc chuyển hướng"
            description="Chuyển đường dẫn cũ sang đường dẫn mới khi trang cũ không còn tồn tại."
            actions={
                canManage && (
                    <Button type="primary" onClick={() => edit(null)}>
                        Thêm quy tắc
                    </Button>
                )
            }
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
            <Table<Rule>
                rowKey="id"
                dataSource={rules}
                loading={loading}
                pagination={false}
                scroll={{ x: 'max-content' }}
                locale={{ emptyText: 'Chưa có quy tắc chuyển hướng nào.' }}
                columns={[
                    {
                        title: 'Từ',
                        dataIndex: 'from',
                        key: 'from',
                        render: (value: string) => <Typography.Text code>{value}</Typography.Text>,
                    },
                    {
                        title: 'Đến',
                        dataIndex: 'to',
                        key: 'to',
                        render: (value: string) => <Typography.Text code>{value}</Typography.Text>,
                    },
                    {
                        title: 'Mã HTTP',
                        dataIndex: 'status',
                        key: 'status',
                        render: (value: number) => <Tag>{value}</Tag>,
                    },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        hidden: !canManage,
                        render: (_, rule) => (
                            <Space>
                                <Button size="small" onClick={() => edit(rule)}>
                                    Sửa
                                </Button>
                                <Popconfirm
                                    title={`Xóa quy tắc chuyển hướng từ "${rule.from}"?`}
                                    okText="Xóa"
                                    cancelText="Hủy"
                                    okButtonProps={{ danger: true, loading: deleting === rule.id }}
                                    onConfirm={() => void remove(rule)}
                                >
                                    <Button size="small" danger disabled={deleting !== null}>
                                        Xóa
                                    </Button>
                                </Popconfirm>
                            </Space>
                        ),
                    },
                ]}
            />
            <Modal
                title={editing ? 'Sửa quy tắc chuyển hướng' : 'Thêm quy tắc chuyển hướng'}
                open={open}
                onCancel={() => setOpen(false)}
                onOk={() => form.submit()}
                okText={editing ? 'Lưu thay đổi' : 'Tạo quy tắc'}
                cancelText="Hủy"
                confirmLoading={saving}
            >
                <Form form={form} layout="vertical" onFinish={(values) => void save(values)} requiredMark="optional">
                    <Form.Item
                        name="from"
                        label="Đường dẫn cũ"
                        rules={[{ required: true, whitespace: true, message: 'Hãy nhập đường dẫn cũ.' }]}
                        extra="Bắt đầu bằng /; hỗ trợ tham số như /tin/{id}. Ký tự có dấu cần được mã hóa URL."
                    >
                        <Input placeholder="/duong-dan-cu" maxLength={255} />
                    </Form.Item>
                    <Form.Item
                        name="to"
                        label="Đường dẫn mới"
                        rules={[{ required: true, whitespace: true, message: 'Hãy nhập đường dẫn mới.' }]}
                        extra="Nhập đường dẫn trong ứng dụng hoặc URL thuộc tên miền đã được cấu hình cho phép; dùng lại {id} nếu cần."
                    >
                        <Input placeholder="/my-drive" maxLength={2048} />
                    </Form.Item>
                    <Form.Item name="status" label="Loại chuyển hướng" rules={[{ required: true }]}>
                        <Select
                            options={[
                                { value: 301, label: '301 — Vĩnh viễn' },
                                { value: 302, label: '302 — Tạm thời' },
                                { value: 303, label: '303 — Xem trang khác' },
                                { value: 307, label: '307 — Tạm thời, giữ phương thức' },
                                { value: 308, label: '308 — Vĩnh viễn, giữ phương thức' },
                            ]}
                        />
                    </Form.Item>
                    <Typography.Paragraph type="secondary">
                        Trình duyệt có thể lưu chuyển hướng 301 hoặc 308; hãy dùng 302 khi cần thử trước.
                    </Typography.Paragraph>
                    {formError && <Alert type="error" showIcon title={formError} />}
                </Form>
            </Modal>
        </AdminShell>
    );
}
