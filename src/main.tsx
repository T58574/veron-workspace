import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import './index.css';
import { ErrorBoundary } from './components/ErrorBoundary';
import { I18nProvider } from './i18n';
import { reportClientLog } from './services/api';

// Prevent infinite matryoshka: never initialize the Veron desktop multiplexer inside an iframe
if (window.top !== window) {
  console.warn('[Veron] Running inside sub-frame, multiplexer initialization prevented');
} else {
  window.addEventListener('error', (event) => {
    const loc = event.filename ? `${event.filename}:${event.lineno}:${event.colno}` : 'window';
    reportClientLog('error', loc, event.message || String(event.error || 'Uncaught error'));
  });
  window.addEventListener('unhandledrejection', (event) => {
    const reason =
      event.reason instanceof Error
        ? `${event.reason.message}\n${event.reason.stack || ''}`
        : String(event.reason || 'Unhandled promise rejection');
    reportClientLog('error', 'unhandledrejection', reason);
  });

  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <React.StrictMode>
      <ErrorBoundary>
        <I18nProvider>
          <App />
        </I18nProvider>
      </ErrorBoundary>
    </React.StrictMode>,
  );
}

