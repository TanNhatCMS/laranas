import RoleDashboardPage from '../../components/dashboard/RoleDashboardPage';

export default function AdminDashboard() {
    return (
        <RoleDashboardPage
            admin
            view="admin"
            title="Quản trị hệ thống"
            description="Sức khỏe, lưu trữ, người dùng và bảo trì."
        />
    );
}
