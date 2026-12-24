// Native exception guard paired with ffi_guard.rs.
//
// Whisper, Sherpa and ONNX exceptions such as std::bad_alloc can reach Tokio's catch_unwind and
// abort the process (three crashes in ADR-0021). Wrap the Rust callback and return an error code
// and message.
//
// Never catch all exceptions. Swallowing Rust panics aborts the process. Catch only std::exception
// subclasses from the inference libraries and let Rust panics unwind normally.

#include <cstddef>
#include <cstring>
#include <exception>
#include <stdexcept>

extern "C" {

typedef void (*mojiroku_guarded_fn)(void *);

int mojiroku_cpp_guard(mojiroku_guarded_fn f, void *ctx, char *err,
                       size_t err_len) {
  try {
    f(ctx);
    return 0;
  } catch (const std::exception &e) {
    if (err != nullptr && err_len > 0) {
      std::strncpy(err, e.what(), err_len - 1);
      err[err_len - 1] = '\0';
    }
    return 1;
  }
}

// Throw std::runtime_error so ffi_guard.rs tests can check conversion to Err.
void mojiroku_cpp_guard_test_throw(void *) {
  throw std::runtime_error("test exception from C++");
}

} // extern "C"
