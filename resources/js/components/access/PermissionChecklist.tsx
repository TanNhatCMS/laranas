import { Checkbox, Tag, Typography } from 'antd';
import type { ReactNode } from 'react';

/** Một quyền trong danh mục hệ thống (`POST /api/v1/admin/permissions`). */
export interface SystemPermission {
    id: number;
    name: string;
    label: string;
    group: string;
    description?: string | null;
    /** Tên quyền được cấp kèm (quản lý thì xem được). */
    implies?: string | null;
    in_catalog: boolean;
}

/** Gom quyền theo nhóm, giữ thứ tự của danh mục. */
export function groupPermissions<P extends { group: string }>(permissions: P[]): [string, P[]][] {
    const groups = new Map<string, P[]>();
    for (const permission of permissions) {
        groups.set(permission.group, [...(groups.get(permission.group) ?? []), permission]);
    }
    return [...groups];
}

/** Danh sách quyền theo nhóm. Quyền có sẵn từ vai trò hoặc đi kèm quyền khác thì đánh dấu và khóa lại. */
export default function PermissionChecklist({
    permissions,
    value,
    onChange,
    inherited = [],
    extra,
}: {
    permissions: SystemPermission[];
    value: number[];
    onChange: (ids: number[]) => void;
    /** Id các quyền đã có qua vai trò. */
    inherited?: number[];
    /** Phần thêm cạnh mỗi quyền đang được chọn riêng, ví dụ ô chọn hạn. */
    extra?: (permission: SystemPermission) => ReactNode;
}) {
    const implied = new Set(
        permissions.filter((p) => value.includes(p.id) || inherited.includes(p.id)).map((p) => p.implies),
    );
    return (
        <div className="stack">
            {groupPermissions(permissions.filter((p) => p.in_catalog)).map(([group, items]) => (
                <fieldset key={group}>
                    <legend>
                        <Typography.Text strong>{group}</Typography.Text>
                    </legend>
                    {items.map((permission) => {
                        const fromRole = inherited.includes(permission.id);
                        const locked = fromRole || implied.has(permission.name);
                        return (
                            <div key={permission.id} style={{ padding: '4px 0' }}>
                                <Checkbox
                                    checked={locked || value.includes(permission.id)}
                                    disabled={locked}
                                    onChange={(event) =>
                                        onChange(
                                            event.target.checked
                                                ? [...value, permission.id]
                                                : value.filter((id) => id !== permission.id),
                                        )
                                    }
                                >
                                    {permission.label}
                                </Checkbox>
                                {locked && <Tag>{fromRole ? 'Từ vai trò' : 'Kèm theo'}</Tag>}
                                {value.includes(permission.id) && extra?.(permission)}
                                <div style={{ paddingInlineStart: 24 }}>
                                    <Typography.Text type="secondary">{permission.description}</Typography.Text>
                                </div>
                            </div>
                        );
                    })}
                </fieldset>
            ))}
        </div>
    );
}
