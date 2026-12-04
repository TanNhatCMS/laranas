import DriveViewPage from '../components/DriveViewPage';

export default function SharedWithMe() {
    return (
        <DriveViewPage
            title="Được chia sẻ với tôi"
            endpoint="/api/v1/shared-with-me"
            emptyPage="shared"
            navKey="shared"
        />
    );
}
