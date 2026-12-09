//! `pipeline::` stdlib module — CSP-style channels for inter-thread communication.
//!
//! Channels use Go's "pipeline" metaphor rebranded for HR-Lang's corporate theme.
//! Create a pipeline (channel), send messages through it, and receive them on the other end.
//!
//! ## Usage
//!
//! ```text
//! fr d-_-b pipe ~> pipeline's new // >_<
//!
//! ~//~ In a side_quest block:
//! pipeline's send pipe / 42 // >_<
//!
//! ~//~ In the caller thread:
//! fr d-_-b msg ~> pipeline's recv pipe // >_<
//! ```

use std::sync::{Arc, Mutex};

use crate::{
    error::{ErrorKind, HrError},
    interpreter::value::Value,
    span::Span,
};

type HrResult<T> = Result<T, Vec<HrError>>;

fn pipeline_err(msg: impl Into<String>, span: Span) -> HrError {
    HrError::new(ErrorKind::Runtime, msg, Some(span))
}

/// Dispatch for `pipeline::*` functions.
pub(crate) fn call_pipeline(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "new" => {
            let (tx, rx) = std::sync::mpsc::channel();
            Ok(Value::Channel {
                sender: Arc::new(Mutex::new(tx)),
                receiver: Arc::new(Mutex::new(rx)),
            })
        }

        "send" => {
            // pipeline::send(channel, value)
            match (args.first(), args.get(1)) {
                (
                    Some(Value::Channel { sender, .. }),
                    Some(val),
                ) => {
                    let tx = sender.lock().unwrap();
                    tx.send(val.clone()).map_err(|err| {
                        vec![pipeline_err(
                            format!(
                                "💥 pipeline::send failed ({err}). Channel is closed — your memo was shredded! 📭"
                            ),
                            span,
                        )]
                    })?;
                    Ok(Value::Void)
                }
                _ => Err(vec![pipeline_err(
                    "💥 pipeline::send expects (pipeline, value). 📬",
                    span,
                )]),
            }
        }

        "recv" => {
            // pipeline::recv(channel) — blocks
            match args.first() {
                Some(Value::Channel { receiver, .. }) => {
                    let rx = receiver.lock().unwrap();
                    match rx.recv() {
                        Ok(val) => Ok(val),
                        Err(err) => Err(vec![pipeline_err(
                            format!(
                                "💥 pipeline::recv failed ({err}). Channel is closed — no more memos in the pipeline! 📭"
                            ),
                            span,
                        )]),
                    }
                }
                _ => Err(vec![pipeline_err(
                    "💥 pipeline::recv expects a pipeline. 📬",
                    span,
                )]),
            }
        }

        "try_recv" => {
            // pipeline::try_recv(channel) — non-blocking, returns Option
            match args.first() {
                Some(Value::Channel { receiver, .. }) => {
                    let rx = receiver.lock().unwrap();
                    match rx.try_recv() {
                        Ok(val) => Ok(Value::Option(Some(Box::new(val)))),
                        Err(std::sync::mpsc::TryRecvError::Empty) => Ok(Value::Option(None)),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(vec![pipeline_err(
                            "💥 pipeline::try_recv: channel disconnected! 📭",
                            span,
                        )]),
                    }
                }
                _ => Err(vec![pipeline_err(
                    "💥 pipeline::try_recv expects a pipeline. 📬",
                    span,
                )]),
            }
        }

        _ => Err(vec![pipeline_err(
            format!("💥 Unknown pipeline function '{func}'. The corporate pipeline only supports: new, send, recv, try_recv. 📫"),
            span,
        )]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_span() -> Span {
        Span::new(0, 0, 0, 0)
    }

    #[test]
    fn test_pipeline_new() {
        let result = call_pipeline("new", &[], test_span());
        assert!(result.is_ok());
        let val = result.unwrap();
        assert_eq!(val.type_name(), "pipeline");
    }

    #[test]
    fn test_pipeline_send_recv() {
        let pipe = call_pipeline("new", &[], test_span()).unwrap();
        let msg = Value::Int(42);

        let send_result = call_pipeline("send", &[pipe.clone(), msg], test_span());
        assert!(send_result.is_ok());

        let recv_result = call_pipeline("recv", &[pipe], test_span());
        assert!(recv_result.is_ok());
        match recv_result.unwrap() {
            Value::Int(42) => {} // Expected
            other => panic!("Expected Int(42), got {other}"),
        }
    }

    #[test]
    fn test_pipeline_try_recv_empty() {
        let pipe = call_pipeline("new", &[], test_span()).unwrap();
        let result = call_pipeline("try_recv", &[pipe], test_span());
        assert!(result.is_ok());
        match result.unwrap() {
            Value::Option(None) => {} // Expected
            other => panic!("Expected nope, got {other}"),
        }
    }

    #[test]
    fn test_pipeline_try_recv_with_message() {
        let pipe = call_pipeline("new", &[], test_span()).unwrap();
        let msg = Value::Str("hello from the pipeline".to_string());

        call_pipeline("send", &[pipe.clone(), msg], test_span()).unwrap();

        let result = call_pipeline("try_recv", &[pipe], test_span()).unwrap();
        match result {
            Value::Option(Some(val)) => {
                match *val {
                    Value::Str(ref s) if s == "hello from the pipeline" => {} // Expected
                    ref other => panic!("Expected Str('hello from the pipeline'), got {other}"),
                }
            }
            other => panic!("Expected bet(...), got {other}"),
        }
    }

    #[test]
    fn test_pipeline_unknown_function() {
        let result = call_pipeline("nonexistent", &[], test_span());
        assert!(result.is_err());
    }
}
