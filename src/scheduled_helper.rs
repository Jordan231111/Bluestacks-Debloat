//! Only the App Player 5 scheduled helper. Never create, delete, reschedule
//! or run tasks. A changed task definition requires a fresh review.
use crate::{
    discovery::Installation,
    platform,
    transaction::{Operation, Target, Value},
};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    time::Duration,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

const TASK: &str = r"\BlueStacksHelper_nxt";

fn scheduler(args: &[&str]) -> Result<Vec<u8>> {
    let mut buffer = [0u16; 512];
    // SAFETY: the buffer contains exactly the number of WCHARs passed here.
    let count = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(
        count > 0 && count < buffer.len(),
        "Cannot locate the Windows system directory"
    );
    let exe = PathBuf::from(OsString::from_wide(&buffer[..count])).join("schtasks.exe");
    platform::run(
        &exe,
        &args.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        Duration::from_secs(10),
    )
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Result<Node<'a, 'input>> {
    let mut children = node.children().filter(|c| c.has_tag_name(name));
    let item = children
        .next()
        .with_context(|| format!("Missing task field {name}"))?;
    ensure!(children.next().is_none(), "Duplicate task field {name}");
    Ok(item)
}

fn parse(bytes: &[u8], helper: &Path) -> Result<(String, bool)> {
    // The legacy tool can emit either UTF-16LE or plain text, independent
    // of the encoding declared in its XML prolog.
    let mut xml = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[b'<', 0]) {
        let (pairs, tail) = bytes
            .strip_prefix(&[0xff, 0xfe])
            .unwrap_or(bytes)
            .as_chunks::<2>();
        ensure!(tail.is_empty(), "Truncated task definition");
        String::from_utf16(
            &pairs
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>(),
        )?
    } else {
        std::str::from_utf8(bytes)?.to_owned()
    };
    let doc = Document::parse(&xml)?;
    let task = doc.root_element();
    ensure!(
        task.has_tag_name("Task"),
        "Expected a Windows task definition"
    );
    let actions = child(task, "Actions")?;
    let exec = child(actions, "Exec")?;
    ensure!(
        actions.children().filter(Node::is_element).count() == 1,
        "The BlueStacks task has additional actions"
    );
    let program = child(exec, "Command")?
        .text()
        .unwrap_or_default()
        .trim()
        .trim_matches('"');
    let arguments = child(exec, "Arguments")?.text().unwrap_or_default().trim();
    ensure!(
        helper
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("BlueStacksHelper.exe"))
            && helper.is_absolute()
            && platform::same_path(Path::new(program), helper)
            && arguments == "-sr",
        "The scheduled helper does not match this installation"
    );
    let settings = child(task, "Settings")?;
    let mut switches = settings.children().filter(|n| n.has_tag_name("Enabled"));
    let switch = switches.next();
    ensure!(
        switches.next().is_none(),
        "Ambiguous scheduled helper status"
    );
    let enabled = match switch.map(|node| node.text().unwrap_or_default().trim()) {
        None | Some("true" | "1") => true,
        Some("false" | "0") => false,
        _ => anyhow::bail!("Unknown scheduled helper status"),
    };
    if let Some(node) = switch {
        let range = node.range();
        xml.replace_range(range, "");
    }
    let stable = xml
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Ok((platform::hash(stable.as_bytes()), enabled))
}

fn status(helper: &Path) -> Result<(String, bool)> {
    ensure!(helper.is_file(), "BlueStacksHelper.exe is missing");
    let xml = scheduler(&["/Query", "/TN", TASK, "/XML"])?;
    parse(&xml, helper)
}

pub(crate) fn plan(installation: &Installation) -> Result<Option<Operation>> {
    let helper = installation.install_dir.join("BlueStacksHelper.exe");
    if !helper.is_file() {
        return Ok(None);
    }
    let (definition, enabled) = status(&helper)?;
    Ok(enabled.then_some(Operation {
        label: "Pause the scheduled BlueStacks helper".into(),
        target: Target::ScheduledHelper { helper, definition },
        before: Value::Number(1),
        after: Value::Number(0),
    }))
}

pub(crate) fn read(helper: &Path, expected: &str) -> Result<Value> {
    let (actual, enabled) = status(helper)?;
    ensure!(
        actual == expected,
        "The scheduled task changed. Review the helper again."
    );
    Ok(Value::Number(u8::from(enabled)))
}

pub(crate) fn set(value: &Value) -> Result<()> {
    let action = match value {
        Value::Number(0) => "/Disable",
        Value::Number(1) => "/Enable",
        _ => anyhow::bail!("Unexpected scheduled helper state"),
    };
    scheduler(&["/Change", "/TN", TASK, action])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const XML: &str = r#"<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<Settings>
<Hidden>false</Hidden>
</Settings>
<Triggers><TimeTrigger><Enabled>false</Enabled></TimeTrigger></Triggers>
<Actions><Exec><Command>C:\Apps\BlueStacksHelper.exe</Command><Arguments>-sr</Arguments></Exec></Actions>
</Task>"#;
    #[test]
    fn only_the_global_enable_switch_can_change_between_apply_and_restore() {
        let helper = Path::new(r"C:\Apps\BlueStacksHelper.exe");
        let (original, enabled) = parse(XML.as_bytes(), helper).unwrap();
        assert!(enabled);
        let updated = XML.replace("</Settings>", "<Enabled>false</Enabled>\n</Settings>");
        let wide = std::iter::once(0xfeff)
            .chain(updated.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(parse(&wide, helper).unwrap(), (original.clone(), false));
        assert_ne!(
            parse(
                XML.replace("<Hidden>false", "<Hidden>true").as_bytes(),
                helper
            )
            .unwrap()
            .0,
            original
        );
        assert!(parse(&wide[..wide.len() - 1], helper).is_err());
    }
    #[test]
    fn refuses_other_installations_extra_commands_and_ambiguous_status() {
        let helper = Path::new(r"C:\Apps\BlueStacksHelper.exe");
        for bad in [
            XML.replace("Apps", "Other"),
            XML.replace("-sr", "-sr -other"),
            XML.replace("</Actions>", "<Exec/></Actions>"),
            XML.replace("</Actions>", "<ComHandler/></Actions>"),
            XML.replace("</Settings>", "<Enabled>maybe</Enabled></Settings>"),
            XML.replace(
                "</Settings>",
                "<Enabled>1</Enabled><Enabled>0</Enabled></Settings>",
            ),
        ] {
            assert!(parse(bad.as_bytes(), helper).is_err());
        }
    }
}
