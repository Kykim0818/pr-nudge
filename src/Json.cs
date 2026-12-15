using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Web.Script.Serialization;

namespace PrNudge
{
    /// <summary>JavaScriptSerializer가 돌려주는 Dictionary/object[] 트리를 안전하게 탐색한다.</summary>
    static class J
    {
        static readonly JavaScriptSerializer S = new JavaScriptSerializer { MaxJsonLength = int.MaxValue };

        public static object Parse(string s) { return S.DeserializeObject(s); }
        public static string Write(object o) { return S.Serialize(o); }

        public static object Get(object o, params string[] path)
        {
            foreach (string key in path)
            {
                Dictionary<string, object> d = o as Dictionary<string, object>;
                if (d == null || !d.TryGetValue(key, out o)) return null;
            }
            return o;
        }

        public static string Str(object o, params string[] path)
        {
            object v = Get(o, path);
            return v == null ? null : Convert.ToString(v, CultureInfo.InvariantCulture);
        }

        public static bool Bool(object o, params string[] path)
        {
            object v = Get(o, path);
            return v is bool && (bool)v;
        }

        public static int Int(object o, int fallback, params string[] path)
        {
            object v = Get(o, path);
            if (v == null) return fallback;
            try { return Convert.ToInt32(v, CultureInfo.InvariantCulture); }
            catch (Exception) { return fallback; }
        }

        public static IEnumerable<object> Arr(object o, params string[] path)
        {
            IList list = Get(o, path) as IList;
            if (list == null) yield break;
            foreach (object item in list) yield return item;
        }

        public static DateTime? Date(object o, params string[] path)
        {
            return ParseDate(Str(o, path));
        }

        public static DateTime? ParseDate(string s)
        {
            if (string.IsNullOrEmpty(s)) return null;
            DateTime dt;
            if (DateTime.TryParse(s, CultureInfo.InvariantCulture,
                DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal, out dt)) return dt;
            return null;
        }

        public static string Iso(DateTime? utc)
        {
            return utc.HasValue ? utc.Value.ToString("o", CultureInfo.InvariantCulture) : null;
        }
    }
}
