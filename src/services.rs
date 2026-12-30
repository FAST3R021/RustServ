use std::ptr;
use windows_sys::Win32::System::Services::*;

pub struct ServiceItem {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub pid: u32,
    pub start_type: String,
}

fn wide_to_string(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }

    let mut len = 0;
    unsafe {
        while *text.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    }
}

fn state_name(state: u32) -> String {
    match state {
        1 => "Stopped".to_string(),
        2 => "Start Pending".to_string(),
        3 => "Stop Pending".to_string(),
        4 => "Running".to_string(),
        5 => "Continue Pending".to_string(),
        6 => "Pause Pending".to_string(),
        7 => "Paused".to_string(),
        _ => "Unknown".to_string(),
    }
}

pub fn list_services() -> Vec<ServiceItem> {
    let mut result = Vec::new();

    unsafe {
        let manager = OpenSCManagerW(
            ptr::null(),
            ptr::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        );

        if manager.is_null() {
            println!("Could not open service manager");
            return result;
        }

        let mut bytes_needed = 0u32;
        let mut services_returned = 0u32;
        let mut resume_handle = 0u32;

        EnumServicesStatusExW(
            manager,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            ptr::null_mut(),
            0,
            &mut bytes_needed,
            &mut services_returned,
            &mut resume_handle,
            ptr::null(),
        );

        let mut buffer = vec![0u8; bytes_needed as usize];
        resume_handle = 0;

        let ok = EnumServicesStatusExW(
            manager,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            buffer.as_mut_ptr(),
            bytes_needed,
            &mut bytes_needed,
            &mut services_returned,
            &mut resume_handle,
            ptr::null(),
        );

        if ok == 0 {
            println!("Enum failed: {}", std::io::Error::last_os_error());
            CloseServiceHandle(manager);
            return result;
        }

        let items = std::slice::from_raw_parts(
            buffer.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
            services_returned as usize,
        );

        for item in items {
            result.push(ServiceItem {
                name: wide_to_string(item.lpServiceName),
                display_name: wide_to_string(item.lpDisplayName),
                state: state_name(item.ServiceStatusProcess.dwCurrentState),
                pid: item.ServiceStatusProcess.dwProcessId,
                start_type: String::new(),
            });
        }

        CloseServiceHandle(manager);
    }

        if let Ok(manager) = windows_service::service_manager::ServiceManager::local_computer(
        None::<&str>,
        windows_service::service_manager::ServiceManagerAccess::CONNECT,
    ) {
        for service in result.iter_mut() {
            if let Ok(handle) = manager.open_service(
                &service.name,
                windows_service::service::ServiceAccess::QUERY_CONFIG,
            ) {
                if let Ok(config) = handle.query_config() {
                                        service.start_type = match config.start_type {
                        windows_service::service::ServiceStartType::AutoStart => {
                            "Automatic".to_string()
                        }
                        windows_service::service::ServiceStartType::OnDemand => {
                            "Manual".to_string()
                        }
                        windows_service::service::ServiceStartType::Disabled => {
                            "Disabled".to_string()
                        }
                        windows_service::service::ServiceStartType::BootStart => {
                            "Boot".to_string()
                        }
                        windows_service::service::ServiceStartType::SystemStart => {
                            "System".to_string()
                        }
                    };
                }
            }
        }
    }
    result
}