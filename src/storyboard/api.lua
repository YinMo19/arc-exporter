local function proxy(id)
    if id == nil then return nil end
    local obj = {id=id}
    return setmetatable(obj, {__index=function(_, key)
        return function(...)
            local args={...}
            if args[1]==obj then table.remove(args,1) end
            for i,v in ipairs(args) do
                if type(v)=="table" and rawget(v,"id") then args[i]=v.id end
            end
            local value=__host(id,key,args)
            local name=string.lower(key)
            if id==-1 and (name:sub(1,3)=="get" or name:sub(1,6)=="create") then
                return proxy(value)
            end
            return value
        end
    end})
end
Scene=proxy(-1)
function register(o,t,d,f) return __host(-1,"register",{o.id,t,d,f}) end
function getCombo(...) return __host(-1,"getCombo",{...}) end
local function util(family)
    return setmetatable({}, {__index=function(_,key)
        return function(...) return __host(-1,family.."."..key,{...}) end
    end})
end
Ease,Color,Flat=util("ease"),util("color"),util("flat")
Math=setmetatable({PI=math.pi},{__index=function(_,k) return math[string.lower(k)] end})
