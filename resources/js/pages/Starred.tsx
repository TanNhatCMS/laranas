import DriveViewPage from '../components/DriveViewPage';

export default function Starred() {
    return <DriveViewPage title="Gắn sao" endpoint="/api/v1/starred" emptyPage="starred" navKey="starred" />;
}
