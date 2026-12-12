import { Head, Link, usePage } from '@inertiajs/react';
import { UserOutlined } from '@ant-design/icons';
import { Button, Card, Flex, Space, Statistic, Table, Tag, Tooltip, Typography } from 'antd';
import type { ReactNode } from 'react';
import type { GlobalRole, SharedProps } from '../../types/models';
import TopMenu from '../TopMenu';

export interface PersonalStats {
    used_bytes: number;
    quota_bytes: number;
    file_count: number;
    files_by_type: { type: string; count: number }[];
    recent_files: { id: number; name: string | null; type: string; size: number; updated_at: string }[];
    active_share_links: number;
    starred: number;
    logins_30d: { successful: number; failed: number };
}

export interface TeamStats {
    share_links: { active: number; revoked: number; expired: number };
    logins_7d: { day: string; successful: number; failed: number; blocked: number }[];
    uploads_7d: { day: string; count: number }[];
    top_uploaders: { id: number; name: string; username: string; files: number }[];
}

export interface SystemStats {
    total_users: number;
    total_files: number;
    total_folders: number;
    total_used_bytes: number;
    disk_total_bytes: number | null;
    disk_free_bytes: number | null;
    disk_used_percent: number | null;
    status: 'ok' | 'warning' | 'error';
    admins: number;
    managers: number;
    storage_disks: number;
}

export const ROLE_LABEL: Record<GlobalRole, { text: string; color: string }> = {
    admin: { text: 'Quản trị viên', color: 'red' },
    manager: { text: 'Quản lý', color: 'gold' },
    member: { text: 'Thành viên', color: 'blue' },
};

export const TYPE_LABEL: Record<string, string> = {
    document: 'Tài liệu',
    image: 'Hình ảnh',
    video: 'Video',
    audio: 'Âm thanh',
    link: 'Liên kết',
    file: 'Khác',
};

export const LOGIN_COLORS = { successful: '#16a34a', failed: '#f59e0b', blocked: '#dc2626' };

export function percent(used: number, total: number): number {
    if (total <= 0) return 0;
    return Math.min(100, Math.round((used / total) * 1000) / 10);
}

export function shortDay(day: string): string {
    const [, month, date] = day.split('-');
    return `${date}/${month}`;
}

export function formatDate(value: string): string {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? value : date.toLocaleString('vi-VN');
}

export interface QuickAction {
    label: string;
    href: string;
    icon?: ReactNode;
}

/** Page frame shared by the three role dashboards: header card with title, role tag and quick actions. */
export function DashboardShell({
    role,
    title,
    description,
    actions,
    children,
}: {
    role: GlobalRole;
    title: string;
    description: string;
    actions: QuickAction[];
    children: ReactNode;
}) {
    const { auth } = usePage<SharedProps>().props;
    const roleLabel = ROLE_LABEL[role];
    return (
        <div className="min-h-screen bg-gray-50 pt-16">
            <Head title={title} />
            <TopMenu />
            <main className="mx-auto max-w-7xl px-4 py-6">
                <Card className="mb-6">
                    <Flex justify="space-between" align="center" wrap gap={16}>
                        <div>
                            <Space align="center" size="middle">
                                <Typography.Title level={3} style={{ margin: 0 }}>
                                    {title}
                                </Typography.Title>
                                <Tag color={roleLabel.color}>{roleLabel.text}</Tag>
                            </Space>
                            <Typography.Paragraph type="secondary" style={{ margin: '4px 0 0' }}>
                                Xin chào {auth.user?.name ?? ''} — {description}
                            </Typography.Paragraph>
                        </div>
                        <Space wrap>
                            {actions.map((action) => (
                                <Link key={action.href} href={action.href}>
                                    <Button icon={action.icon}>{action.label}</Button>
                                </Link>
                            ))}
                        </Space>
                    </Flex>
                </Card>
                {children}
            </main>
        </div>
    );
}

export function Section({ title, extra, children }: { title: string; extra?: ReactNode; children: ReactNode }) {
    return (
        <section className="mb-6" aria-label={title}>
            <Flex justify="space-between" align="center" className="mb-3">
                <Typography.Title level={4} style={{ margin: 0 }}>
                    {title}
                </Typography.Title>
                {extra}
            </Flex>
            {children}
        </section>
    );
}

export function StatCard({ title, value, icon }: { title: string; value: number | string; icon: ReactNode }) {
    return (
        <Card size="small" className="h-full">
            <Statistic title={title} value={value} prefix={icon} />
        </Card>
    );
}

/** Simple stacked bar chart (antd has no charts); one bar per day, tooltip with the numbers. */
export function DayBars({
    data,
}: {
    data: { day: string; segments: { label: string; value: number; color: string }[] }[];
}) {
    const max = Math.max(1, ...data.map((d) => d.segments.reduce((sum, s) => sum + s.value, 0)));
    return (
        <Flex gap={8} align="flex-end" style={{ height: 140 }} role="img" aria-label="Biểu đồ theo ngày">
            {data.map((d) => {
                const total = d.segments.reduce((sum, s) => sum + s.value, 0);
                return (
                    <Tooltip
                        key={d.day}
                        title={
                            <>
                                <div>{shortDay(d.day)}</div>
                                {d.segments.map((s) => (
                                    <div key={s.label}>
                                        {s.label}: {s.value}
                                    </div>
                                ))}
                            </>
                        }
                    >
                        <Flex vertical align="center" style={{ flex: 1, height: '100%' }} justify="flex-end">
                            <div
                                style={{
                                    width: '100%',
                                    maxWidth: 36,
                                    height: `${(total / max) * 100}%`,
                                    minHeight: total > 0 ? 4 : 1,
                                    display: 'flex',
                                    flexDirection: 'column-reverse',
                                    borderRadius: 4,
                                    overflow: 'hidden',
                                    background: total > 0 ? undefined : '#e5e7eb',
                                }}
                            >
                                {d.segments.map((s) => (
                                    <div
                                        key={s.label}
                                        style={{
                                            height: `${total > 0 ? (s.value / total) * 100 : 0}%`,
                                            background: s.color,
                                        }}
                                    />
                                ))}
                            </div>
                            <Typography.Text type="secondary" style={{ fontSize: 11, marginTop: 4 }}>
                                {shortDay(d.day)}
                            </Typography.Text>
                        </Flex>
                    </Tooltip>
                );
            })}
        </Flex>
    );
}

export function Legend({ items }: { items: { label: string; color: string }[] }) {
    return (
        <Space size="middle" wrap>
            {items.map((item) => (
                <Space key={item.label} size={4}>
                    <span
                        style={{
                            display: 'inline-block',
                            width: 10,
                            height: 10,
                            borderRadius: 2,
                            background: item.color,
                        }}
                    />
                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                        {item.label}
                    </Typography.Text>
                </Space>
            ))}
        </Space>
    );
}

/** Login chart of the last 7 days; `failed` from the server includes the blocked attempts. */
export function LoginChart({ days }: { days: TeamStats['logins_7d'] }) {
    return (
        <>
            <DayBars
                data={days.map((d) => ({
                    day: d.day,
                    segments: [
                        { label: 'Thành công', value: d.successful, color: LOGIN_COLORS.successful },
                        { label: 'Thất bại', value: Math.max(0, d.failed - d.blocked), color: LOGIN_COLORS.failed },
                        { label: 'Bị chặn', value: d.blocked, color: LOGIN_COLORS.blocked },
                    ],
                }))}
            />
            <Legend
                items={[
                    { label: 'Thành công', color: LOGIN_COLORS.successful },
                    { label: 'Thất bại', color: LOGIN_COLORS.failed },
                    { label: 'Bị chặn', color: LOGIN_COLORS.blocked },
                ]}
            />
        </>
    );
}

export function UploadChart({ days }: { days: TeamStats['uploads_7d'] }) {
    return (
        <DayBars
            data={days.map((d) => ({ day: d.day, segments: [{ label: 'Tệp', value: d.count, color: '#2563eb' }] }))}
        />
    );
}

export function TopUploadersTable({ rows }: { rows: TeamStats['top_uploaders'] }) {
    return (
        <Table
            size="small"
            rowKey="id"
            pagination={false}
            dataSource={rows}
            locale={{ emptyText: 'Chưa có tệp tải lên' }}
            columns={[
                {
                    title: 'Người dùng',
                    key: 'user',
                    render: (_, u) => (
                        <Space>
                            <UserOutlined />
                            <span>{u.name}</span>
                            <Typography.Text type="secondary">@{u.username}</Typography.Text>
                        </Space>
                    ),
                },
                { title: 'Tệp', dataIndex: 'files', key: 'files', align: 'right', width: 80 },
            ]}
        />
    );
}
