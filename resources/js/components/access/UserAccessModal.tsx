import { Alert, Checkbox, Input, Modal, Typography } from 'antd';
import { useEffect, useState } from 'react';
import { apiPost } from '../../lib/api';
import { expiryToIso, isoToInput } from '../../lib/expiry';
import Spinner from '../Spinner';
import PermissionChecklist, { type SystemPermission } from './PermissionChecklist';

export interface AssignableRole {
    id: number;
    name: string;
    is_system: boolean;
    permissions: { id: number; name: string }[];
}

interface Access {
    role_ids: number[];
    permission_ids: number[];
    /** Id → RFC 3339; missing means no expiry. */
    role_expirations: Record<string, string>;
    permission_expirations: Record<string, string>;
}

/** Ô chọn hạn của một vai trò hoặc quyền; để trống là vĩnh viễn. */
function ExpiryInput({
    label,
    id,
    value,
    onChange,
}: {
    label: string;
    id: number;
    value: Record<string, string>;
    onChange: (next: Record<string, string>) => void;
}) {
    return (
        <Input
            type="datetime-local"
            size="small"
            aria-label={`Hạn của ${label}`}
            title="Để trống là không có hạn"
            style={{ width: 200 }}
            value={isoToInput(value[id])}
            onChange={(event) => {
                const { [id]: _, ...rest } = value;
                const at = expiryToIso(event.target.value);
                onChange(at ? { ...rest, [id]: at } : rest);
            }}
        />
    );
}

const LOAD_ERROR = 'Không tải được vai trò và quyền.';
const SAVE_ERROR = 'Không lưu được vai trò và quyền.';

/** Gán vai trò tùy chỉnh và quyền hệ thống thêm cho một người (chỉ admin). */
export default function UserAccessModal({
    user,
    roles,
    onClose,
    onSaved,
}: {
    user: { id: number; name: string; username: string };
    roles: AssignableRole[];
    onClose: () => void;
    onSaved: () => void;
}) {
    const [permissions, setPermissions] = useState<SystemPermission[]>([]);
    const [access, setAccess] = useState<Access | null>(null);
    const [error, setError] = useState('');
    const [saving, setSaving] = useState(false);

    useEffect(() => {
        let cancelled = false;
        async function load() {
            try {
                const [catalog, current] = await Promise.all([
                    apiPost<{ permissions: SystemPermission[] }>('/api/v1/admin/permissions'),
                    apiPost<Access>('/api/v1/admin/users/access', { user_id: user.id }),
                ]);
                if (cancelled) return;
                if (!catalog.success || !current.success || !current.data) {
                    setError(catalog.message ?? current.message ?? LOAD_ERROR);
                    return;
                }
                setPermissions(catalog.data?.permissions ?? []);
                setAccess({
                    role_ids: current.data.role_ids,
                    permission_ids: current.data.permission_ids,
                    role_expirations: current.data.role_expirations ?? {},
                    permission_expirations: current.data.permission_expirations ?? {},
                });
            } catch (err) {
                if (!cancelled) setError(err instanceof Error ? err.message : LOAD_ERROR);
            }
        }
        void load();
        return () => {
            cancelled = true;
        };
    }, [user.id]);

    async function save() {
        if (!access) return;
        setSaving(true);
        setError('');
        try {
            const res = await apiPost('/api/v1/admin/users/access/update', { user_id: user.id, ...access });
            if (res.success) onSaved();
            else setError(res.message ?? SAVE_ERROR);
        } catch (err) {
            setError(err instanceof Error ? err.message : SAVE_ERROR);
        } finally {
            setSaving(false);
        }
    }

    const custom = roles.filter((role) => !role.is_system);
    const inherited = custom
        .filter((role) => access?.role_ids.includes(role.id))
        .flatMap((role) => role.permissions.map((permission) => permission.id));

    return (
        <Modal
            open
            title={`Vai trò & quyền của ${user.name} (${user.username})`}
            okText="Lưu"
            cancelText="Hủy"
            confirmLoading={saving}
            okButtonProps={{ disabled: access === null }}
            onOk={() => void save()}
            onCancel={onClose}
        >
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            {access === null ? (
                !error && <Spinner />
            ) : (
                <div className="stack">
                    <Typography.Text type="secondary">
                        Chỉ mở các trang quản trị. Quyền trên thư mục đổi ở phần chia sẻ của từng thư mục.
                    </Typography.Text>
                    <div>
                        <Typography.Title level={5}>Vai trò tùy chỉnh</Typography.Title>
                        {custom.length === 0 ? (
                            <Typography.Text type="secondary">
                                Chưa có vai trò tùy chỉnh. Tạo ở trang Vai trò.
                            </Typography.Text>
                        ) : (
                            custom.map((role) => (
                                <div key={role.id} style={{ padding: '4px 0' }}>
                                    <Checkbox
                                        checked={access.role_ids.includes(role.id)}
                                        onChange={(event) =>
                                            setAccess({
                                                ...access,
                                                role_ids: event.target.checked
                                                    ? [...access.role_ids, role.id]
                                                    : access.role_ids.filter((id) => id !== role.id),
                                            })
                                        }
                                    >
                                        {role.name}
                                    </Checkbox>
                                    {access.role_ids.includes(role.id) && (
                                        <ExpiryInput
                                            label={role.name}
                                            id={role.id}
                                            value={access.role_expirations}
                                            onChange={(role_expirations) => setAccess({ ...access, role_expirations })}
                                        />
                                    )}
                                </div>
                            ))
                        )}
                    </div>
                    <div>
                        <Typography.Title level={5}>Quyền gán thêm</Typography.Title>
                        <PermissionChecklist
                            permissions={permissions}
                            value={access.permission_ids}
                            inherited={inherited}
                            onChange={(ids) => setAccess({ ...access, permission_ids: ids })}
                            extra={(permission) => (
                                <ExpiryInput
                                    label={permission.label}
                                    id={permission.id}
                                    value={access.permission_expirations}
                                    onChange={(permission_expirations) =>
                                        setAccess({ ...access, permission_expirations })
                                    }
                                />
                            )}
                        />
                    </div>
                </div>
            )}
        </Modal>
    );
}
