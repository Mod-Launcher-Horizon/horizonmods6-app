/** Whether the app runs on Linux, by what the web view says of itself. */
export const onLinux = () => /\bLinux\b/.test(navigator.userAgent);
