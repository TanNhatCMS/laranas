import { CloudUploadOutlined, LinkOutlined, LoginOutlined, StopOutlined } from '@ant-design/icons';
import { Link } from '@inertiajs/react';
import { Card, Col, Row, Statistic } from 'antd';
import {
    DashboardShell,
    LoginChart,
    Section,
    TopUploadersTable,
    UploadChart,
    type TeamStats,
} from '../../components/dashboard/widgets';

/** Bảng điều khiển nhóm: liên kết chia sẻ, đăng nhập và tải lên của toàn bộ người dùng. */
export default function ManagerDashboard({ team }: { team: TeamStats }) {
    const logins = team.logins_7d.reduce(
        (sum, d) => ({ ok: sum.ok + d.successful, failed: sum.failed + d.failed, blocked: sum.blocked + d.blocked }),
        { ok: 0, failed: 0, blocked: 0 },
    );
    const uploads = team.uploads_7d.reduce((sum, d) => sum + d.count, 0);
    return (
        <DashboardShell
            role="manager"
            title="Bảng điều khiển nhóm"
            description="theo dõi chia sẻ và hoạt động của nhóm."
            actions={[
                { label: 'Liên kết chia sẻ', href: '/manager/share-links', icon: <LinkOutlined /> },
                { label: 'Lượt đăng nhập', href: '/manager/login-attempts', icon: <LoginOutlined /> },
            ]}
        >
            <Section title="7 ngày qua">
                <Row gutter={[16, 16]}>
                    <Col xs={12} md={6}>
                        <Card size="small">
                            <Statistic title="Đăng nhập thành công" value={logins.ok} prefix={<LoginOutlined />} />
                        </Card>
                    </Col>
                    <Col xs={12} md={6}>
                        <Card size="small">
                            <Statistic
                                title="Đăng nhập thất bại"
                                value={logins.failed}
                                valueStyle={{ color: logins.failed > 0 ? '#f59e0b' : undefined }}
                            />
                        </Card>
                    </Col>
                    <Col xs={12} md={6}>
                        <Card size="small">
                            <Statistic
                                title="Bị chặn"
                                value={logins.blocked}
                                prefix={<StopOutlined />}
                                valueStyle={{ color: logins.blocked > 0 ? '#dc2626' : undefined }}
                            />
                        </Card>
                    </Col>
                    <Col xs={12} md={6}>
                        <Card size="small">
                            <Statistic title="Tệp tải lên" value={uploads} prefix={<CloudUploadOutlined />} />
                        </Card>
                    </Col>
                    <Col xs={24} lg={14}>
                        <Card
                            size="small"
                            title="Đăng nhập theo ngày"
                            extra={<Link href="/manager/login-attempts">Chi tiết</Link>}
                        >
                            <LoginChart days={team.logins_7d} />
                        </Card>
                    </Col>
                    <Col xs={24} lg={10}>
                        <Card size="small" title="Tải lên theo ngày">
                            <UploadChart days={team.uploads_7d} />
                        </Card>
                    </Col>
                </Row>
            </Section>

            <Row gutter={[16, 16]}>
                <Col xs={24} lg={10}>
                    <Section title="Liên kết chia sẻ" extra={<Link href="/manager/share-links">Danh sách</Link>}>
                        <Card size="small">
                            <Row gutter={8}>
                                <Col span={8}>
                                    <Statistic
                                        title="Đang mở"
                                        value={team.share_links.active}
                                        valueStyle={{ color: '#16a34a' }}
                                    />
                                </Col>
                                <Col span={8}>
                                    <Statistic
                                        title="Hết hạn"
                                        value={team.share_links.expired}
                                        valueStyle={{ color: '#ca8a04' }}
                                    />
                                </Col>
                                <Col span={8}>
                                    <Statistic
                                        title="Thu hồi"
                                        value={team.share_links.revoked}
                                        valueStyle={{ color: '#6b7280' }}
                                    />
                                </Col>
                            </Row>
                        </Card>
                    </Section>
                </Col>
                <Col xs={24} lg={14}>
                    <Section title="Tải lên nhiều nhất (30 ngày)">
                        <Card size="small">
                            <TopUploadersTable rows={team.top_uploaders} />
                        </Card>
                    </Section>
                </Col>
            </Row>
        </DashboardShell>
    );
}
