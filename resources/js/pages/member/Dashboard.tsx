import {
    CloudUploadOutlined,
    FileOutlined,
    HistoryOutlined,
    LinkOutlined,
    LoginOutlined,
    SafetyOutlined,
    StarOutlined,
} from '@ant-design/icons';
import { Link } from '@inertiajs/react';
import { Alert, Card, Col, Empty, Flex, List, Progress, Row, Statistic, Typography } from 'antd';
import {
    DashboardShell,
    formatDate,
    percent,
    Section,
    StatCard,
    TYPE_LABEL,
    type PersonalStats,
} from '../../components/dashboard/widgets';
import { convertBytes } from '../../lib/api';

/** Không gian cá nhân: dung lượng, tệp, liên kết và lịch sử đăng nhập của chính người dùng. */
export default function MemberDashboard({ personal }: { personal: PersonalStats }) {
    const quotaPercent = percent(personal.used_bytes, personal.quota_bytes);
    const totalTyped = personal.files_by_type.reduce((sum, t) => sum + t.count, 0);
    return (
        <DashboardShell
            role="member"
            title="Không gian của tôi"
            description="tổng quan tệp và hoạt động của bạn."
            actions={[
                { label: 'Mở thư mục', href: '/', icon: <CloudUploadOutlined /> },
                { label: 'Gần đây', href: '/recent', icon: <HistoryOutlined /> },
                { label: 'Liên kết chia sẻ', href: '/share-links', icon: <LinkOutlined /> },
            ]}
        >
            {quotaPercent >= 90 && (
                <Alert
                    className="mb-6"
                    type="warning"
                    showIcon
                    message="Dung lượng sắp đầy"
                    description="Hãy dọn thùng rác hoặc xóa bớt tệp cũ để tiếp tục tải lên."
                />
            )}
            <Section title="Lưu trữ">
                <Row gutter={[16, 16]}>
                    <Col xs={24} lg={8}>
                        <Card size="small" title="Dung lượng" className="h-full">
                            <Flex vertical align="center" gap={8}>
                                <Progress
                                    type="dashboard"
                                    percent={quotaPercent}
                                    status={quotaPercent >= 90 ? 'exception' : 'normal'}
                                />
                                <Typography.Text>
                                    {convertBytes(personal.used_bytes)} / {convertBytes(personal.quota_bytes)}
                                </Typography.Text>
                            </Flex>
                        </Card>
                    </Col>
                    <Col xs={24} lg={16}>
                        <Row gutter={[16, 16]}>
                            <Col xs={12} md={8}>
                                <StatCard title="Tệp" value={personal.file_count} icon={<FileOutlined />} />
                            </Col>
                            <Col xs={12} md={8}>
                                <StatCard title="Gắn sao" value={personal.starred} icon={<StarOutlined />} />
                            </Col>
                            <Col xs={24} md={8}>
                                <StatCard
                                    title="Liên kết đang mở"
                                    value={personal.active_share_links}
                                    icon={<LinkOutlined />}
                                />
                            </Col>
                            <Col xs={24}>
                                <Card size="small" title="Tệp theo loại">
                                    {totalTyped === 0 ? (
                                        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="Chưa có tệp nào" />
                                    ) : (
                                        personal.files_by_type.map((t) => (
                                            <Flex key={t.type} align="center" gap={12}>
                                                <Typography.Text style={{ width: 90 }}>
                                                    {TYPE_LABEL[t.type] ?? t.type}
                                                </Typography.Text>
                                                <Progress
                                                    percent={percent(t.count, totalTyped)}
                                                    format={() => t.count}
                                                    style={{ flex: 1, margin: 0 }}
                                                />
                                            </Flex>
                                        ))
                                    )}
                                </Card>
                            </Col>
                        </Row>
                    </Col>
                </Row>
            </Section>

            <Row gutter={[16, 16]}>
                <Col xs={24} lg={16}>
                    <Section title="Tệp cập nhật gần đây" extra={<Link href="/recent">Xem tất cả</Link>}>
                        <Card size="small">
                            <List
                                dataSource={personal.recent_files}
                                locale={{ emptyText: 'Chưa có tệp nào' }}
                                renderItem={(file) => (
                                    <List.Item
                                        extra={
                                            <Typography.Text type="secondary">
                                                {convertBytes(file.size)}
                                            </Typography.Text>
                                        }
                                    >
                                        <List.Item.Meta
                                            avatar={<FileOutlined />}
                                            title={file.name ?? '(không tên)'}
                                            description={`${TYPE_LABEL[file.type] ?? file.type} · ${formatDate(file.updated_at)}`}
                                        />
                                    </List.Item>
                                )}
                            />
                        </Card>
                    </Section>
                </Col>
                <Col xs={24} lg={8}>
                    <Section title="Bảo mật" extra={<Link href="/security/logins">Lịch sử</Link>}>
                        <Card size="small">
                            <Statistic
                                title="Đăng nhập thành công (30 ngày)"
                                value={personal.logins_30d.successful}
                                prefix={<LoginOutlined />}
                            />
                            <Statistic
                                className="mt-4"
                                title="Đăng nhập thất bại (30 ngày)"
                                value={personal.logins_30d.failed}
                                prefix={<SafetyOutlined />}
                                valueStyle={{ color: personal.logins_30d.failed > 0 ? '#dc2626' : undefined }}
                            />
                        </Card>
                    </Section>
                </Col>
            </Row>
        </DashboardShell>
    );
}
