import DriveViewPage from '../components/DriveViewPage';

export default function Recent() {
    return <DriveViewPage title="Gần đây" endpoint="/api/v1/recent" emptyPage="recent" navKey="recent" />;
}
