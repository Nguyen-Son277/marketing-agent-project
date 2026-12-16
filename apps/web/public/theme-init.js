/**
 * Synchronous pre-paint theme initializer loaded from `<head>` before the module bundle.
 *
 * Served as a static same-origin script so strict `Content-Security-Policy: default-src 'self'`
 * blocks zero scripts while still preventing dark-mode FOUC on initial load.
 * Keep the storage key in sync with `apps/web/src/lib/theme-store.ts`.
 */
;(function () {
  var KEY = 'ma.theme'
  var theme = 'light'
  try {
    var stored = window.localStorage.getItem(KEY)
    if (stored === 'light' || stored === 'dark') {
      theme = stored
    } else if (
      window.matchMedia &&
      window.matchMedia('(prefers-color-scheme: dark)').matches
    ) {
      theme = 'dark'
    }
  } catch (error) {
    // Ignore storage access errors in restricted/private browser contexts.
  }
  document.documentElement.setAttribute('data-theme', theme)
  document.documentElement.style.colorScheme = theme
})()
