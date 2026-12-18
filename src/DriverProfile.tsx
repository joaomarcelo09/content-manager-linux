import { useState } from "react";

const key = "cm.driver.v1";
const empty = { driver: "", guid: "" };
function valid(driver: string, guid: string) {
  return (
    driver.trim() === driver &&
    driver.length > 0 &&
    new TextEncoder().encode(driver).length <= 64 &&
    !/[;#[\]\p{Cc}\u2028\u2029]/u.test(driver) &&
    /^7656\d{13}$/.test(guid)
  );
}
export function readDriver() {
  try {
    const { driver, guid } = JSON.parse(window.localStorage.getItem(key) ?? "{}");
    if (typeof driver === "string" && typeof guid === "string" && valid(driver, guid))
      return { driver, guid };
  } catch {
    return empty;
  }
  return empty;
}
export function DriverProfile() {
  const [profile, set] = useState(readDriver);
  const [notice, message] = useState("");
  function save(clear: boolean) {
    try {
      const driver = profile.driver.trim(),
        guid = profile.guid.trim();
      if (clear) {
        window.localStorage.removeItem(key);
        set(empty);
      } else {
        if (!valid(driver, guid)) {
          message("Enter a driver name and your 17-digit SteamID64 starting with 7656.");
          return;
        }
        window.localStorage.setItem(key, JSON.stringify({ driver, guid }));
        set({ driver, guid });
      }
      message(clear ? "Driver profile removed." : "Driver saved for future online sessions.");
    } catch {
      message("Local storage unavailable. Your profile could not be changed.");
    }
  }
  return (
    <div className="package">
      <h3>Online driver</h3>
      <p>
        Save your name and SteamID64 on this device to fill in online invitations. Server passwords
        stay out of your profile.
      </p>
      <div className="tuneGrid">
        <label>
          Driver name
          <input
            autoComplete="off"
            maxLength={64}
            value={profile.driver}
            onChange={(e) => {
              message("");
              set({ ...profile, driver: e.target.value });
            }}
          />
        </label>
        <label>
          SteamID64
          <input
            autoComplete="off"
            inputMode="numeric"
            maxLength={17}
            placeholder="17 digits"
            value={profile.guid}
            onChange={(e) => {
              message("");
              set({ ...profile, guid: e.target.value });
            }}
          />
        </label>
      </div>
      <div className="driveActions">
        <button onClick={() => save(false)}>Save driver</button>
        <button className="secondary" onClick={() => save(true)}>
          Forget driver
        </button>
      </div>
      {notice && <p role="status">{notice}</p>}
    </div>
  );
}
