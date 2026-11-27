Tells the application why the device woke
([`Application::woke`](crate::stack::Application::woke)), with a
[`Cx`](crate::stack::Cx), and nothing else: the work the wake brings is
done by the next [`step`](Stack::step). The loop calls it after every
[`Sleep::sleep`](crate::hal::Sleep::sleep).
