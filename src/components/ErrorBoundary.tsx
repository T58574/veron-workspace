import { Component, ErrorInfo, ReactNode } from 'react';

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  public state: State = {
    hasError: false,
    error: null
  };

  public static getDerivedStateFromError(error: Error): State {
    return { hasError: true, error };
  }

  public componentDidCatch(error: Error, errorInfo: ErrorInfo) {
    console.error('Uncaught error:', error, errorInfo);
  }

  public render() {
    if (this.state.hasError) {
      return (
        <div className="flex flex-col items-center justify-center h-screen w-screen bg-veron-bg text-veron-text p-4">
          <div className="p-6 bg-veron-card border border-veron-warning/30 rounded-2xl shadow-pop flex flex-col items-center gap-4 max-w-md w-full">
            <h2 className="text-xl font-bold text-veron-warning">Something went wrong</h2>
            <p className="text-sm text-veron-muted text-center break-words w-full">
              {this.state.error?.toString()}
            </p>
            <button
              onClick={() => window.location.reload()}
              className="mt-2 px-6 py-2 bg-accent text-accent-fg font-semibold rounded-xl shadow-sm transition-all press-scale"
            >
              Reload
            </button>
          </div>
        </div>
      );
    }

    return this.props.children;
  }
}
