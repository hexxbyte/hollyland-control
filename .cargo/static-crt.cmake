# wxWidgets picks its own C runtime and wxdragon-sys does not pass crt-static on to it.
set(wxBUILD_USE_STATIC_RUNTIME ON CACHE BOOL "" FORCE)
