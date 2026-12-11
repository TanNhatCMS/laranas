import {
    CloudServerOutlined,
    DatabaseOutlined,
    FileOutlined,
    FolderOutlined,
    HddOutlined,
    LoginOutlined,
    SafetyCertificateOutlined,
    TeamOutlined,
    UserAddOutlined,
} from '@ant-design/icons';
import { Link } from '@inertiajs/react';
import { Alert, Card, Col, Empty, Flex, Progress, Row, Statistic, Tag, Typography } from 'antd';
import {
    DashboardShell,
    LoginChart,
    percent,
    Section,
    StatCard,
    TopUploadersTable,
    UploadChart,
    type SystemStats,
    type TeamStats,
} from '../../components/dashboard/widgets';
import { convertBytes } from '../../lib/api';

const STATUS_COLOR: Record<SystemStats['status'], string> = {
    ok: '#16a34a',
    warning: '#ca8a04',
    error: '#dc2626',
};

const STATUS_TEXT: Record<SystemStats['status'], string> = {
    ok: 'Ổn định',
    warning: 'Sắp đầy',
    error: 'Nguy hiểm',
};

/** Quản trị hệ thống: tài nguyên, người dùng, ổ đĩa và an ninh đăng nhập. */
export default function AdminDashboard({ system, team }: { system: SystemStats; team: TeamStats }) {
    const diskPercent = system.disk_used_percent === null ? null : Math.round(system.disk_used_percent * 10) / 10;
    const members = Math.max(0, system.total_users - system.admins - system.managers);
    const blocked = team.logins_7d.reduce((sum, d) => sum + d.blocked, 0);
    return (
        <DashboardShell
            role="admin"
            title="Quản trị hệ thống"
            description="tình trạng máy chủ, người dùng và an ninh."
            actions={[
                { label: 'Tạo người dùng', href: '/register', icon: <UserAddOutlined /> },
                { label: 'Ổ đĩa', href: '/admin/disks', icon: <HddOutlined /> },
                { label: 'Sức khỏe', href: '/admin/health', icon: <SafetyCertificateOutlined /> },
            ]}
        >
            {system.status !== 'ok' && (
                <Alert
                    className="mb-6"
                    type={system.status === 'error' ? 'error' : 'warning'}
                    showIcon
                    message={
                        diskPercent === null
                            ? 'Không đọc được dung lượng ổ đĩa máy chủ'
                            : `Ổ đĩa đã dùng ${diskPercent}%`
                    }
                    action={<Link href="/admin/disks">Xử lý</Link>}
                />
            )}
            <Section
                title="Tài nguyên"
                extra={<Tag color={STATUS_COLOR[system.status]}>{STATUS_TEXT[system.status]}</Tag>}
            >
                <Row gutter={[16, 16]}>
                    <Col xs={12} md={6}>
                        <StatCard title="Người dùng" value={system.total_users} icon={<TeamOutlined />} />
                    </Col>
                    <Col xs={12} md={6}>
                        <StatCard title="Thư mục" value={system.total_folders} icon={<FolderOutlined />} />
                    </Col>
                    <Col xs={12} md={6}>
                        <StatCard title="Tệp" value={system.total_files} icon={<FileOutlined />} />
                    </Col>
                    <Col xs={12} md={6}>
                        <StatCard
                            title="Đã lưu trữ"
                            value={convertBytes(system.total_used_bytes)}
                            icon={<DatabaseOutlined />}
                        />
                    </Col>
                    <Col xs={24} md={8}>
                        <Card size="small" title="Ổ đĩa máy chủ" className="h-full">
                            {diskPercent === null ? (
                                <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="Không đọc được dung lượng" />
                            ) : (
                                <Flex vertical align="center" gap={8}>
                                    <Progress
                                        type="dashboard"
                                        percent={diskPercent}
                                        strokeColor={STATUS_COLOR[system.status]}
                                    />
                                    <Typography.Text>
                                        Còn trống {convertBytes(system.disk_free_bytes ?? 0)} /{' '}
                                        {convertBytes(system.disk_total_bytes ?? 0)}
                                    </Typography.Text>
                                </Flex>
                            )}
                        </Card>
                    </Col>
                    <Col xs={24} md={8}>
                        <Card
                            size="small"
                            title="Người dùng theo vai trò"
                            className="h-full"
                            extra={<Link href="/admin/users">Danh sách</Link>}
                        >
                            {[
                                { label: 'Quản trị viên', value: system.admins, color: '#dc2626' },
                                { label: 'Quản lý', value: system.managers, color: '#ca8a04' },
                                { label: 'Thành viên', value: members, color: '#2563eb' },
                            ].map((r) => (
                                <Flex key={r.label} align="center" gap={12}>
                                    <Typography.Text style={{ width: 100 }}>{r.label}</Typography.Text>
                                    <Progress
                                        percent={percent(r.value, system.total_users)}
                                        strokeColor={r.color}
                                        format={() => r.value}
                                        style={{ flex: 1, margin: 0 }}
                                    />
                                </Flex>
                            ))}
                        </Card>
                    </Col>
                    <Col xs={24} md={8}>
                        <Card size="small" title="Hạ tầng" className="h-full">
                            <Statistic
                                title="Ổ lưu trữ đã cấu hình"
                                value={system.storage_disks}
                                prefix={<CloudServerOutlined />}
                            />
                            <Statistic
                                className="mt-4"
                                title="Liên kết chia sẻ đang mở"
                                value={team.share_links.active}
                            />
                        </Card>
                    </Col>
                </Row>
            </Section>

            <Section
                title="An ninh & hoạt động (7 ngày)"
                extra={
                    <Link href="/admin/login-attempts">
                        <LoginOutlined /> Lượt đăng nhập
                        {blocked > 0 && (
                            <Tag color="red" className="ml-2">
                                {blocked} bị chặn
                            </Tag>
                        )}
                    </Link>
                }
            >
                <Row gutter={[16, 16]}>
                    <Col xs={24} lg={12}>
                        <Card size="small" title="Đăng nhập theo ngày">
                            <LoginChart days={team.logins_7d} />
                        </Card>
                    </Col>
                    <Col xs={24} lg={12}>
                        <Card size="small" title="Tải lên theo ngày">
                            <UploadChart days={team.uploads_7d} />
                        </Card>
                    </Col>
                    <Col xs={24}>
                        <Card size="small" title="Tải lên nhiều nhất (30 ngày)">
                            <TopUploadersTable rows={team.top_uploaders} />
                        </Card>
                    </Col>
                </Row>
            </Section>
        </DashboardShell>
    );
}
