// Questions in the app's own dialog instead of a Windows message box. Takes the same options as the dialog plugin.
import { useStore } from "../store";

export interface AskOptions {
  title: string;
  kind?: "info" | "warning" | "error";
  okLabel?: string;
  cancelLabel?: string;
}

export interface Question extends AskOptions {
  message: string;
  answer: (yes: boolean) => void;
}

/** Resolves to true when the user agrees. A question that is still open is answered with no. */
export function ask(message: string, options: AskOptions): Promise<boolean> {
  return new Promise((resolve) => {
    useStore.getState().question?.answer(false);
    useStore.setState({
      question: {
        ...options,
        message,
        answer: (yes) => {
          useStore.setState({ question: null });
          resolve(yes);
        },
      },
    });
  });
}
