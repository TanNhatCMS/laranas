import RoleDashboardPage from '../../components/dashboard/RoleDashboardPage';

export default function MemberDashboard() {
    return (
        <RoleDashboardPage
            admin
            view="member"
            title="Không gian của tôi"
            description="Tệp, chia sẻ và hoạt động của bạn."
        />
    );
}
