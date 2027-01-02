import { Component, type ErrorInfo, type ReactNode } from "react";

interface Props {
  title: string;
  children: ReactNode;
}

interface State {
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[Orion ${this.props.title}] UI error:`, error, info);
  }

  render() {
    if (this.state.error) {
      return (
        <div
          style={{
            height: "100dvh",
            width: "100vw",
            padding: 24,
            boxSizing: "border-box",
            background: "#0d0e11",
            color: "#f4f3ef",
            fontFamily: "system-ui, sans-serif",
            display: "flex",
            flexDirection: "column",
            gap: 12,
          }}
        >
          <h2 style={{ margin: 0, color: "#ff6961", fontSize: 16 }}>
            Orion {this.props.title} Error
          </h2>
          <pre
            style={{
              margin: 0,
              padding: 12,
              borderRadius: 10,
              background: "rgba(255,255,255,0.06)",
              fontSize: 12,
              whiteSpace: "pre-wrap",
              overflow: "auto",
            }}
          >
            {this.state.error.message}
            {"\n"}
            {this.state.error.stack}
          </pre>
        </div>
      );
    }
    return this.props.children;
  }
}
