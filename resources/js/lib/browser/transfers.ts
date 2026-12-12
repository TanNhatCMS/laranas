import { createDeltaUploadTransport } from './deltaTransport';
import { configureUploadQueue, getUploadQueue, type UploadQueue } from './uploadQueue';

/**
 * The module-level upload queue shared by every page (Requirement 11.14). It lives outside
 * React so running transfers survive Inertia page visits. Created on first use with the delta
 * upload transport unless a queue was configured earlier (tests do that). The web no longer
 * uses the `/api/v1/upload/*` sessions; they stay for other API clients.
 */
export function transferQueue(): UploadQueue {
    try {
        return getUploadQueue();
    } catch {
        return configureUploadQueue({
            transport: createDeltaUploadTransport(),
        });
    }
}
