import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import './index.css';
import { ErrorBoundary } from './components/ErrorBoundary';
import { I18nProvider } from './i18n';

// Prevent infinite matryoshka: never initialize the Veron desktop multiplexer inside an iframe
if (window.top !== window) {
  console.warn('[Veron] Running inside sub-frame, multiplexer initialization prevented');
} else {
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

