import { configureUploadQueue, getUploadQueue, type UploadQueue } from './uploadQueue';
import { createHttpUploadTransport } from './uploadTransport';

/**
 * The module-level upload queue shared by every page (Requirement 11.14). It lives outside
 * React so running transfers survive Inertia page visits. Created on first use with the real
 * HTTP transport unless a queue was configured earlier (tests do that).
 */
export function transferQueue(): UploadQueue {
    try {
        return getUploadQueue();
    } catch {
        return configureUploadQueue({ transport: createHttpUploadTransport() });
    }
}
